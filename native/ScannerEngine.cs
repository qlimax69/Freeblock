using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.IO;
using System.Linq;
using System.Runtime.InteropServices;
using System.Text.RegularExpressions;
using System.Threading;
using System.Web.Script.Serialization;
using System.Xml.Linq;
using Microsoft.Win32;

namespace EspacioLimpio
{
    public static class ScannerEngine
    {
        // --- Win32 P/Invoke for Recycle Bin ---
        // Alineación natural: el .exe es x64 y con Pack = 4 la API devuelve E_INVALIDARG.
        [StructLayout(LayoutKind.Sequential)]
        private struct SHQUERYRBINFO
        {
            public int cbSize;
            public long i64Size;
            public long i64NumItems;
        }

        [DllImport("shell32.dll", CharSet = CharSet.Unicode)]
        private static extern int SHQueryRecycleBin(string pszRootPath, ref SHQUERYRBINFO pSHQueryRBInfo);

        [DllImport("shell32.dll", CharSet = CharSet.Unicode)]
        private static extern int SHEmptyRecycleBin(IntPtr hwnd, string pszRootPath, uint dwFlags);

        [StructLayout(LayoutKind.Sequential, CharSet = CharSet.Unicode)]
        private struct SHFILEOPSTRUCT
        {
            public IntPtr hwnd;
            public uint wFunc;
            public string pFrom;
            public string pTo;
            public ushort fFlags;
            public bool fAnyOperationsAborted;
            public IntPtr hNameMappings;
            public string lpszProgressTitle;
        }

        [DllImport("shell32.dll", CharSet = CharSet.Unicode)]
        private static extern int SHFileOperation(ref SHFILEOPSTRUCT op);

        private const uint FO_DELETE = 3;
        private const ushort FOF_SILENT = 0x4, FOF_NOCONFIRMATION = 0x10, FOF_ALLOWUNDO = 0x40, FOF_NOERRORUI = 0x400;
        // Avisa si un archivo no cabe en la Papelera, en vez de borrarlo para siempre.
        private const ushort FOF_WANTNUKEWARNING = 0x4000;

        private const uint SHERB_NOCONFIRMATION = 0x00000001;
        private const uint SHERB_NOPROGRESSUI = 0x00000002;
        private const uint SHERB_NOSOUND = 0x00000004;

        // --- Categories ---
        public static readonly Dictionary<string, string> CategoryLabels = new Dictionary<string, string>
        {
            { "videos", "Vídeos" },
            { "archives", "Comprimidos e ISOs" },
            { "installers", "Instaladores" },
            { "images", "Imágenes" },
            { "audio", "Audio" },
            { "documents", "Documentos" },
            { "other", "Otros pesados" }
        };

        private static readonly Dictionary<string, HashSet<string>> CategoryExts = new Dictionary<string, HashSet<string>>
        {
            { "videos", new HashSet<string>(StringComparer.OrdinalIgnoreCase) { ".mp4", ".mkv", ".avi", ".mov", ".wmv", ".webm", ".flv", ".m4v", ".mpg", ".mpeg", ".ts", ".3gp" } },
            { "archives", new HashSet<string>(StringComparer.OrdinalIgnoreCase) { ".zip", ".rar", ".7z", ".iso", ".img", ".tar", ".gz", ".bz2", ".xz", ".vhd", ".vhdx", ".vmdk", ".dmg" } },
            { "installers", new HashSet<string>(StringComparer.OrdinalIgnoreCase) { ".exe", ".msi", ".msix", ".appx", ".cab", ".msp" } },
            { "images", new HashSet<string>(StringComparer.OrdinalIgnoreCase) { ".png", ".jpg", ".jpeg", ".webp", ".gif", ".bmp", ".tiff", ".tif", ".psd", ".raw", ".cr2", ".nef", ".arw", ".heic", ".ai", ".svg" } },
            { "audio", new HashSet<string>(StringComparer.OrdinalIgnoreCase) { ".mp3", ".wav", ".flac", ".aac", ".ogg", ".m4a", ".wma", ".opus", ".aiff" } },
            { "documents", new HashSet<string>(StringComparer.OrdinalIgnoreCase) { ".pdf", ".doc", ".docx", ".xls", ".xlsx", ".ppt", ".pptx", ".csv", ".epub", ".odt", ".ods", ".txt", ".md" } }
        };

        private static readonly HashSet<string> SkipDirNames = new HashSet<string>(StringComparer.OrdinalIgnoreCase)
        {
            "windows", "system volume information", "$recycle.bin", "$windows.~bt", "$windows.~ws",
            "recovery", "perflogs", "msocache", "config.msi", "programdata", "winsxs", "node_modules", ".git"
        };

        private static readonly string[] ProtectedPrefixes =
        {
            Environment.GetFolderPath(Environment.SpecialFolder.Windows).ToLowerInvariant(),
            Environment.GetFolderPath(Environment.SpecialFolder.ProgramFiles).ToLowerInvariant() + @"\windowsapps"
        };

        private static readonly Regex ProtectedAnyDrive = new Regex(
            @"^[a-z]:\\(system volume information|\$recycle\.bin|pagefile\.sys|hiberfil\.sys|swapfile\.sys)(\\|$)", RegexOptions.Compiled);

        // Offline | RecallOnOpen | RecallOnDataAccess: archivos de OneDrive que solo están en la nube.
        private const FileAttributes CloudOnly = (FileAttributes)(0x1000 | 0x40000 | 0x400000);

        private static readonly Regex GamePublisherRegex = new Regex(
            @"(valve|steam|epic games|ubisoft|electronic arts|\bea\b|riot games|blizzard|activision|rockstar|gog\.com|cd projekt|bethesda|bandai namco|capcom|square enix|sega|2k games|take-two|paradox|devolver|larian|battlestate|fromsoftware|mihoyo|hoyoverse|wargaming|gaijin|krafton|mojang|xbox game studios|playstation)",
            RegexOptions.IgnoreCase | RegexOptions.Compiled);

        private static readonly Regex GamePathRegex = new Regex(
            @"(\\steamapps\\|\\epic games\\|\\xboxgames\\|\\riot games\\|\\ubisoft game launcher\\|\\ea games\\|\\origin games\\|\\gog galaxy\\games\\|\\battle\.net\\|\\games\\)",
            RegexOptions.IgnoreCase | RegexOptions.Compiled);

        private static readonly Regex NonGameNameRegex = new Regex(
            @"(launcher|client|redistributable|runtime|sdk|driver|overlay|anti-cheat|^steam$|ubisoft connect|gog galaxy|^ea app$|^origin$|^battle\.net$)",
            RegexOptions.IgnoreCase | RegexOptions.Compiled);

        public static string CategorizeFile(string filePath)
        {
            string ext = Path.GetExtension(filePath) ?? "";
            foreach (var kv in CategoryExts)
            {
                if (kv.Value.Contains(ext)) return kv.Key;
            }
            return "other";
        }

        public static bool IsProtectedPath(string targetPath)
        {
            if (string.IsNullOrWhiteSpace(targetPath)) return true;
            string norm = Path.GetFullPath(targetPath).TrimEnd('\\').ToLowerInvariant();
            if (norm.Length <= 2 && norm.EndsWith(":")) return true;
            if (ProtectedAnyDrive.IsMatch(norm)) return true;
            foreach (string p in ProtectedPrefixes)
            {
                if (norm == p || norm.StartsWith(p + "\\")) return true;
            }
            return false;
        }

        // --- 1. Drives ---
        public static List<DriveItem> GetDrives()
        {
            var result = new List<DriveItem>();
            foreach (var d in DriveInfo.GetDrives())
            {
                try
                {
                    if (!d.IsReady || d.DriveType != DriveType.Fixed) continue;
                    long total = d.TotalSize;
                    long free = d.AvailableFreeSpace;
                    long used = Math.Max(0, total - free);
                    double pct = total > 0 ? Math.Round((used * 100.0) / total, 1) : 0;
                    result.Add(new DriveItem
                    {
                        Letter = d.Name.TrimEnd('\\'),
                        Root = d.Name,
                        Label = string.IsNullOrEmpty(d.VolumeLabel) ? "Disco local" : d.VolumeLabel,
                        FileSystem = d.DriveFormat,
                        TotalBytes = total,
                        UsedBytes = used,
                        FreeBytes = free,
                        UsedPercent = pct
                    });
                }
                catch { }
            }
            return result;
        }

        // --- 2. Installed Games & Programs ---
        public static Tuple<List<InstalledItem>, List<InstalledItem>> GetInstalledSoftware(List<DriveItem> drives)
        {
            var gamesMap = new Dictionary<string, InstalledItem>(StringComparer.OrdinalIgnoreCase);
            var programsMap = new Dictionary<string, InstalledItem>(StringComparer.OrdinalIgnoreCase);

            foreach (var g in GetSteamGames())
            {
                AddOrUpdateBest(gamesMap, g);
            }
            foreach (var g in GetEpicGames())
            {
                AddOrUpdateBest(gamesMap, g);
            }
            foreach (var g in GetXboxGames(drives))
            {
                AddOrUpdateBest(gamesMap, g);
            }

            var steamIds = new HashSet<string>(gamesMap.Values.Where(g => g.SteamAppId != null).Select(g => g.SteamAppId));
            foreach (var app in GetRegistryApps())
            {
                if (string.IsNullOrWhiteSpace(app.Name)) continue;
                if (app.SteamAppId != null && steamIds.Contains(app.SteamAppId)) continue;
                string key = app.Name.Trim();

                if (gamesMap.ContainsKey(key))
                {
                    var existing = gamesMap[key];
                    if (string.IsNullOrEmpty(existing.InstallDate) && !string.IsNullOrEmpty(app.InstallDate))
                        existing.InstallDate = app.InstallDate;
                    if (string.IsNullOrEmpty(existing.UninstallCommand) && !string.IsNullOrEmpty(app.UninstallCommand))
                    {
                        existing.UninstallCommand = app.UninstallCommand;
                        existing.IsUriUninstall = app.IsUriUninstall;
                    }
                    continue;
                }

                if (app.IsGame)
                    AddOrUpdateBest(gamesMap, app);
                else
                    AddOrUpdateBest(programsMap, app);
            }

            var games = gamesMap.Values.OrderByDescending(x => x.SizeBytes).ThenBy(x => x.Name).ToList();
            var programs = programsMap.Values.OrderByDescending(x => x.SizeBytes).ThenBy(x => x.Name).ToList();
            return Tuple.Create(games, programs);
        }

        private static void AddOrUpdateBest(Dictionary<string, InstalledItem> map, InstalledItem item)
        {
            string key = (item.Name ?? "").Trim();
            if (string.IsNullOrEmpty(key)) return;
            if (!map.ContainsKey(key) || item.SizeBytes > map[key].SizeBytes)
            {
                map[key] = item;
            }
        }

        private static List<InstalledItem> GetSteamGames()
        {
            var games = new List<InstalledItem>();
            var steamDirs = new HashSet<string>(StringComparer.OrdinalIgnoreCase)
            {
                @"C:\Program Files (x86)\Steam",
                @"C:\Program Files\Steam",
                @"D:\Steam",
                @"E:\Steam"
            };

            try
            {
                using (var k = Registry.CurrentUser.OpenSubKey(@"Software\Valve\Steam"))
                {
                    var p = k != null ? k.GetValue("SteamPath") as string : null;
                    if (!string.IsNullOrEmpty(p)) steamDirs.Add(p.Replace('/', '\\'));
                }
            }
            catch { }

            try
            {
                using (var k = Registry.LocalMachine.OpenSubKey(@"SOFTWARE\WOW6432Node\Valve\Steam"))
                {
                    var p = k != null ? k.GetValue("InstallPath") as string : null;
                    if (!string.IsNullOrEmpty(p)) steamDirs.Add(p.Replace('/', '\\'));
                }
            }
            catch { }

            var libraries = new HashSet<string>(StringComparer.OrdinalIgnoreCase);
            foreach (var dir in steamDirs)
            {
                string vdf = Path.Combine(dir, "steamapps", "libraryfolders.vdf");
                if (!File.Exists(vdf)) continue;
                libraries.Add(dir);
                try
                {
                    string text = File.ReadAllText(vdf);
                    foreach (Match m in Regex.Matches(text, "\"path\"\\s+\"([^\"]+)\"", RegexOptions.IgnoreCase))
                    {
                        libraries.Add(m.Groups[1].Value.Replace("\\\\", "\\"));
                    }
                }
                catch { }
            }

            var playtimes = GetSteamPlaytimes(libraries);
            var seenAppIds = new HashSet<string>();
            foreach (var lib in libraries)
            {
                string steamapps = Path.Combine(lib, "steamapps");
                if (!Directory.Exists(steamapps)) continue;
                string[] files;
                try { files = Directory.GetFiles(steamapps, "appmanifest_*.acf"); }
                catch { continue; }

                foreach (string acf in files)
                {
                    try
                    {
                        string content = File.ReadAllText(acf);
                        string appid = ExtractVdfValue(content, "appid");
                        string name = ExtractVdfValue(content, "name");
                        string installdir = ExtractVdfValue(content, "installdir");
                        long size = 0;
                        long.TryParse(ExtractVdfValue(content, "SizeOnDisk"), out size);
                        long lastUpdated = 0;
                        long.TryParse(ExtractVdfValue(content, "LastUpdated"), out lastUpdated);

                        if (string.IsNullOrEmpty(appid) || string.IsNullOrEmpty(name) || appid == "228980" || seenAppIds.Contains(appid))
                            continue;
                        seenAppIds.Add(appid);

                        string fullInstall = !string.IsNullOrEmpty(installdir) ? Path.Combine(steamapps, "common", installdir) : "";
                        string dateStr = lastUpdated > 0
                            ? FromUnix(lastUpdated).ToString("yyyy-MM-dd")
                            : "";

                        long lastPlayed = 0;
                        long.TryParse(ExtractVdfValue(content, "LastPlayed"), out lastPlayed);
                        int minutes = 0;
                        playtimes.TryGetValue(appid, out minutes);

                        games.Add(new InstalledItem
                        {
                            Name = name,
                            Platform = "Steam",
                            SteamAppId = appid,
                            LaunchTarget = "steam://rungameid/" + appid,
                            PlayMinutes = minutes,
                            LastPlayed = lastPlayed > 0 ? FromUnix(lastPlayed) : (DateTime?)null,
                            CoverPath = FindSteamArt(steamDirs, appid, "library_600x900.jpg", "library_capsule.jpg"),
                            HeroPath = FindSteamArt(steamDirs, appid, "library_hero.jpg"),
                            IconPath = FindSteamArt(steamDirs, appid, new string('?', 40) + ".jpg"), // el icono se llama como su hash
                            Publisher = "Steam",
                            SizeBytes = size,
                            InstallLocation = Directory.Exists(fullInstall) ? fullInstall : "",
                            UninstallCommand = "steam://uninstall/" + appid,
                            IsUriUninstall = true,
                            InstallDate = dateStr,
                            IsGame = true
                        });
                    }
                    catch { }
                }
            }

            return games;
        }

        private static DateTime FromUnix(long seconds)
        {
            return new DateTime(1970, 1, 1, 0, 0, 0, DateTimeKind.Utc).AddSeconds(seconds).ToLocalTime();
        }

        private static string FindSteamArt(IEnumerable<string> steamDirs, string appid, params string[] names)
        {
            foreach (string dir in steamDirs)
            {
                string cache = Path.Combine(dir, "appcache", "librarycache", appid);
                if (!Directory.Exists(cache)) continue;
                foreach (string n in names)
                {
                    string hit = Directory.GetFiles(cache, n, SearchOption.AllDirectories).FirstOrDefault();
                    if (hit != null) return hit;
                }
            }
            return null;
        }

        private static Dictionary<string, int> GetSteamPlaytimes(IEnumerable<string> steamDirs)
        {
            var map = new Dictionary<string, int>();
            foreach (string dir in steamDirs)
            {
                try
                {
                    string users = Path.Combine(dir, "userdata");
                    if (!Directory.Exists(users)) continue;
                    foreach (string user in Directory.GetDirectories(users))
                    {
                        string cfg = Path.Combine(user, "config", "localconfig.vdf");
                        if (File.Exists(cfg)) ParseSteamPlaytimes(File.ReadAllText(cfg), map);
                    }
                }
                catch { }
            }
            return map;
        }

        // Con varias cuentas de Steam en el PC se queda con la que más ha jugado.
        public static void ParseSteamPlaytimes(string vdf, Dictionary<string, int> map)
        {
            foreach (Match m in Regex.Matches(vdf, "\"(\\d+)\"\\s*\\{[^{}]*?\"Playtime\"\\s+\"(\\d+)\"", RegexOptions.IgnoreCase))
            {
                int minutes, old;
                if (!int.TryParse(m.Groups[2].Value, out minutes)) continue;
                map.TryGetValue(m.Groups[1].Value, out old);
                map[m.Groups[1].Value] = Math.Max(old, minutes);
            }
        }

        private static string ExtractVdfValue(string content, string key)
        {
            var m = Regex.Match(content, "\"" + key + "\"\\s+\"([^\"]*)\"", RegexOptions.IgnoreCase);
            return m.Success ? m.Groups[1].Value : "";
        }

        private static List<InstalledItem> GetEpicGames()
        {
            var games = new List<InstalledItem>();
            string manifestsDir = @"C:\ProgramData\Epic\EpicGamesLauncher\Data\Manifests";
            if (!Directory.Exists(manifestsDir)) return games;

            try
            {
                foreach (string file in Directory.GetFiles(manifestsDir, "*.item"))
                {
                    try
                    {
                        var json = new JavaScriptSerializer().Deserialize<Dictionary<string, object>>(File.ReadAllText(file));
                        string name = JsonText(json, "DisplayName");
                        if (string.IsNullOrEmpty(name)) continue;
                        string loc = JsonText(json, "InstallLocation");
                        long size = 0;
                        long.TryParse(JsonText(json, "InstallSize"), out size);
                        string exe = Path.Combine(loc, JsonText(json, "LaunchExecutable"));
                        string app = Uri.EscapeDataString(JsonText(json, "CatalogNamespace") + ":" + JsonText(json, "CatalogItemId") + ":" + JsonText(json, "AppName"));

                        games.Add(new InstalledItem
                        {
                            Name = name,
                            Platform = "Epic Games",
                            LaunchTarget = "com.epicgames.launcher://apps/" + app + "?action=launch&silent=true",
                            IconPath = exe,
                            Publisher = "Epic Games",
                            SizeBytes = size,
                            InstallLocation = Directory.Exists(loc) ? loc : "",
                            UninstallCommand = "ms-settings:appsfeatures",
                            IsUriUninstall = true,
                            InstallDate = "",
                            IsGame = true
                        });
                    }
                    catch { }
                }
            }
            catch { }
            return games;
        }

        private static string JsonText(Dictionary<string, object> json, string key)
        {
            object val;
            return json.TryGetValue(key, out val) && val != null ? val.ToString() : "";
        }

        private static List<InstalledItem> GetXboxGames(List<DriveItem> drives)
        {
            var games = new List<InstalledItem>();
            foreach (var d in drives)
            {
                string xboxDir = Path.Combine(d.Root, "XboxGames");
                if (!Directory.Exists(xboxDir)) continue;
                try
                {
                    foreach (string dir in Directory.GetDirectories(xboxDir))
                    {
                        // Sin MicrosoftGame.config no es un juego (p. ej. la carpeta GameSave).
                        string config = Path.Combine(dir, "Content", "MicrosoftGame.config");
                        if (!File.Exists(config)) continue;
                        var xml = XDocument.Load(config).Root;
                        var identity = xml.Element("Identity");
                        var visuals = xml.Element("ShellVisuals");
                        var exe = xml.Descendants("Executable").FirstOrDefault();
                        string logo = visuals == null ? null : (string)visuals.Attribute("Square480x480Logo") ?? (string)visuals.Attribute("StoreLogo");
                        string title = visuals == null ? null : (string)visuals.Attribute("DefaultDisplayName");
                        if (string.IsNullOrEmpty(title) || title.StartsWith("ms-resource")) title = Path.GetFileName(dir);
                        long size = QuickDirSize(dir, 5);
                        games.Add(new InstalledItem
                        {
                            Name = title,
                            LaunchTarget = identity == null ? null : @"shell:AppsFolder\"
                                + Launcher.PackageFamilyName((string)identity.Attribute("Name"), (string)identity.Attribute("Publisher"))
                                + "!" + ((exe == null ? null : (string)exe.Attribute("Id")) ?? "Game"),
                            CoverPath = logo == null ? null : Path.Combine(dir, "Content", logo),
                            Platform = "Xbox / Game Pass",
                            Publisher = "Xbox / Microsoft",
                            SizeBytes = size,
                            InstallLocation = dir,
                            UninstallCommand = "ms-settings:appsfeatures",
                            IsUriUninstall = true,
                            InstallDate = "",
                            IsGame = true
                        });
                    }
                }
                catch { }
            }
            return games;
        }

        private static List<InstalledItem> GetRegistryApps()
        {
            var list = new List<InstalledItem>();
            var roots = new[]
            {
                Tuple.Create(Registry.LocalMachine, @"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall"),
                Tuple.Create(Registry.LocalMachine, @"SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall"),
                Tuple.Create(Registry.CurrentUser, @"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall")
            };

            foreach (var r in roots)
            {
                try
                {
                    using (var baseKey = r.Item1.OpenSubKey(r.Item2))
                    {
                        if (baseKey == null) continue;
                        foreach (string subName in baseKey.GetSubKeyNames())
                        {
                            try
                            {
                                using (var sub = baseKey.OpenSubKey(subName))
                                {
                                    if (sub == null) continue;
                                    string name = sub.GetValue("DisplayName") as string;
                                    if (string.IsNullOrWhiteSpace(name)) continue;
                                    object sysComp = sub.GetValue("SystemComponent");
                                    if (sysComp is int && (int)sysComp == 1) continue;
                                    if (!string.IsNullOrEmpty(sub.GetValue("ParentKeyName") as string)) continue;

                                    string publisher = (sub.GetValue("Publisher") as string ?? "").Trim();
                                    string version = (sub.GetValue("DisplayVersion") as string ?? "").Trim();
                                    string installLoc = (sub.GetValue("InstallLocation") as string ?? "").Replace("\"", "").Replace('/', '\\').Trim();
                                    string uninstall = (sub.GetValue("UninstallString") as string ?? "").Trim();
                                    string rawDate = (sub.GetValue("InstallDate") as string ?? "").Trim();
                                    string installDate = rawDate.Length == 8
                                        ? rawDate.Substring(0, 4) + "-" + rawDate.Substring(4, 2) + "-" + rawDate.Substring(6, 2)
                                        : "";

                                    long sizeKb = 0;
                                    object estSize = sub.GetValue("EstimatedSize");
                                    if (estSize != null) long.TryParse(estSize.ToString(), out sizeKb);

                                    bool isGame = false;
                                    string platform = "Windows";

                                    if (Regex.IsMatch(subName, @"^Steam App \d+$", RegexOptions.IgnoreCase) || uninstall.IndexOf("steam://uninstall", StringComparison.OrdinalIgnoreCase) >= 0)
                                    {
                                        isGame = true;
                                        platform = "Steam";
                                    }
                                    else if (!NonGameNameRegex.IsMatch(name.Trim()) && (GamePathRegex.IsMatch(installLoc) || GamePathRegex.IsMatch(uninstall)))
                                    {
                                        isGame = true;
                                        string combined = installLoc + " " + publisher;
                                        if (combined.IndexOf("ubisoft", StringComparison.OrdinalIgnoreCase) >= 0) platform = "Ubisoft";
                                        else if (combined.IndexOf("riot", StringComparison.OrdinalIgnoreCase) >= 0) platform = "Riot Games";
                                        else if (combined.IndexOf("ea games", StringComparison.OrdinalIgnoreCase) >= 0 || combined.IndexOf("origin", StringComparison.OrdinalIgnoreCase) >= 0) platform = "EA App";
                                        else if (combined.IndexOf("gog", StringComparison.OrdinalIgnoreCase) >= 0) platform = "GOG";
                                        else if (combined.IndexOf("battle.net", StringComparison.OrdinalIgnoreCase) >= 0 || combined.IndexOf("blizzard", StringComparison.OrdinalIgnoreCase) >= 0) platform = "Battle.net";
                                        else if (combined.IndexOf("epic", StringComparison.OrdinalIgnoreCase) >= 0) platform = "Epic Games";
                                        else platform = "PC / Otros";
                                    }
                                    else if (GamePublisherRegex.IsMatch(publisher) && !NonGameNameRegex.IsMatch(name.Trim()))
                                    {
                                        isGame = true;
                                        platform = string.IsNullOrEmpty(publisher) ? "PC / Otros" : publisher;
                                    }

                                    var steamId = Regex.Match(subName, @"^Steam App (\d+)$", RegexOptions.IgnoreCase);
                                    string icon = (sub.GetValue("DisplayIcon") as string ?? "").Replace("\"", "").Trim();
                                    icon = Regex.Replace(icon, @",\s*-?\d+$", "").Replace('/', '\\');

                                    var item = new InstalledItem
                                    {
                                        Name = name.Trim(),
                                        SteamAppId = steamId.Success ? steamId.Groups[1].Value : null,
                                        IconPath = icon,
                                        Publisher = string.IsNullOrEmpty(publisher) ? "Desconocido" : publisher,
                                        Version = version,
                                        Platform = platform,
                                        SizeBytes = sizeKb * 1024L,
                                        InstallLocation = Directory.Exists(installLoc) ? installLoc : "",
                                        UninstallCommand = uninstall,
                                        IsUriUninstall = uninstall.StartsWith("steam://", StringComparison.OrdinalIgnoreCase),
                                        InstallDate = installDate,
                                        IsGame = isGame
                                    };
                                    Launcher.ResolveRegistryTarget(item, subName);
                                    list.Add(item);
                                }
                            }
                            catch { }
                        }
                    }
                }
                catch { }
            }
            return list;
        }

        // --- 3. Large Files & Heavy Folders Scan ---
        public static List<string> GetQuickUserFolders()
        {
            var dirs = new[]
            {
                Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.UserProfile), "Downloads"),
                Environment.GetFolderPath(Environment.SpecialFolder.DesktopDirectory),
                Environment.GetFolderPath(Environment.SpecialFolder.MyDocuments),
                Environment.GetFolderPath(Environment.SpecialFolder.MyVideos),
                Environment.GetFolderPath(Environment.SpecialFolder.MyPictures),
                Environment.GetFolderPath(Environment.SpecialFolder.MyMusic)
            }.Where(Directory.Exists).Distinct(StringComparer.OrdinalIgnoreCase).ToList();
            return dirs;
        }

        public static ScanResult ScanTargets(List<string> targets, long minSizeBytes, CancellationToken ct, Action<ScanProgressInfo> onProgress)
        {
            var files = new List<LargeFileItem>();
            var folders = new Dictionary<string, HeavyFolderItem>(StringComparer.OrdinalIgnoreCase);

            int filesScanned = 0;
            long totalLargeBytes = 0;

            var sinceReport = Stopwatch.StartNew();
            Func<string, int, long> walk = null;
            walk = (dirPath, depth) =>
            {
                if (ct.IsCancellationRequested) return 0;
                if (sinceReport.ElapsedMilliseconds > 120 && onProgress != null)
                {
                    sinceReport.Restart();
                    onProgress(new ScanProgressInfo
                    {
                        FilesScanned = filesScanned,
                        LargeFilesFound = files.Count,
                        TotalLargeBytes = totalLargeBytes,
                        CurrentPath = dirPath
                    });
                }

                long totalDirSize = 0;
                try
                {
                    var di = new DirectoryInfo(dirPath);
                    if ((di.Attributes & FileAttributes.ReparsePoint) != 0) return 0;

                    foreach (var fi in di.EnumerateFiles())
                    {
                        if (ct.IsCancellationRequested) break;
                        try
                        {
                            filesScanned++;
                            if ((fi.Attributes & CloudOnly) != 0) continue;
                            long sz = fi.Length;
                            totalDirSize += sz;
                            if (sz >= minSizeBytes && !IsProtectedPath(fi.FullName))
                            {
                                string cat = CategorizeFile(fi.FullName);
                                files.Add(new LargeFileItem
                                {
                                    FullPath = fi.FullName,
                                    Name = fi.Name,
                                    DirectoryPath = fi.DirectoryName,
                                    Category = cat,
                                    CategoryLabel = CategoryLabels[cat],
                                    SizeBytes = sz,
                                    ModifiedDate = fi.LastWriteTime.ToString("yyyy-MM-dd")
                                });
                                totalLargeBytes += sz;
                            }
                        }
                        catch { }
                    }

                    foreach (var sub in di.EnumerateDirectories())
                    {
                        if (ct.IsCancellationRequested) break;
                        try
                        {
                            if (SkipDirNames.Contains(sub.Name)) continue;
                            if ((sub.Attributes & FileAttributes.ReparsePoint) != 0) continue;
                            totalDirSize += walk(sub.FullName, depth + 1);
                        }
                        catch { }
                    }
                }
                catch { }

                if (depth >= 1 && depth <= 4 && totalDirSize >= 200L * 1024 * 1024)
                {
                    folders[dirPath] = new HeavyFolderItem
                    {
                        FullPath = dirPath,
                        Name = Path.GetFileName(dirPath) ?? dirPath,
                        SizeBytes = totalDirSize
                    };
                }

                return totalDirSize;
            };

            foreach (string t in targets)
            {
                if (ct.IsCancellationRequested) break;
                if (Directory.Exists(t)) walk(t, 0);
            }

            var sortedFiles = files.OrderByDescending(f => f.SizeBytes).Take(2000).ToList();
            var sortedFolders = folders.Values.OrderByDescending(f => f.SizeBytes).Take(100).ToList();

            return new ScanResult
            {
                Files = sortedFiles,
                TopFolders = sortedFolders,
                FilesScanned = filesScanned,
                Cancelled = ct.IsCancellationRequested
            };
        }

        // Borrar suelto un archivo de un juego o programa lo rompe: se marca a quién pertenece para no ofrecerlo.
        public static void MarkOwners(List<LargeFileItem> files, IEnumerable<InstalledItem> installed)
        {
            string home = Environment.GetFolderPath(Environment.SpecialFolder.UserProfile) + "\\";
            var userFolders = GetQuickUserFolders();
            var owners = installed.Where(i => i.HasLocation)
                .Select(i => Tuple.Create(i.InstallLocation.TrimEnd('\\') + "\\", i.Name))
                // Un programa que declara como suya toda una carpeta personal no es dueño de lo que hay dentro.
                .Where(o => o.Item1.Length > 3 && !home.StartsWith(o.Item1, StringComparison.OrdinalIgnoreCase)
                    && !userFolders.Any(u => (u + "\\").StartsWith(o.Item1, StringComparison.OrdinalIgnoreCase)))
                .OrderByDescending(o => o.Item1.Length).ToList();
            owners.Add(Tuple.Create(Environment.GetFolderPath(Environment.SpecialFolder.ProgramFiles) + "\\", "un programa instalado"));
            owners.Add(Tuple.Create(Environment.GetFolderPath(Environment.SpecialFolder.ProgramFilesX86) + "\\", "un programa instalado"));
            foreach (var f in files)
            {
                var owner = owners.FirstOrDefault(o => f.FullPath.StartsWith(o.Item1, StringComparison.OrdinalIgnoreCase));
                if (owner != null) f.Owner = owner.Item2;
            }
        }

        // --- 4. Recycle Bin ---
        public static long GetRecycleBinBytes()
        {
            var info = new SHQUERYRBINFO { cbSize = Marshal.SizeOf(typeof(SHQUERYRBINFO)) };
            return SHQueryRecycleBin(null, ref info) == 0 ? info.i64Size : 0;
        }

        public static long QuickDirSize(string dirPath, int maxDepth)
        {
            if (maxDepth < 0 || !Directory.Exists(dirPath)) return 0;
            long total = 0;
            try
            {
                var di = new DirectoryInfo(dirPath);
                if ((di.Attributes & FileAttributes.ReparsePoint) != 0) return 0;
                foreach (var fi in di.EnumerateFiles())
                {
                    try { total += fi.Length; } catch { }
                }
                if (maxDepth > 0)
                {
                    foreach (var sub in di.EnumerateDirectories())
                    {
                        try { total += QuickDirSize(sub.FullName, maxDepth - 1); } catch { }
                    }
                }
            }
            catch { }
            return total;
        }

        // --- 5. Safe Actions ---
        public static void RevealInExplorer(string path)
        {
            if (string.IsNullOrEmpty(path)) return;
            path = Path.GetFullPath(path);
            if (Directory.Exists(path))
                Process.Start("explorer.exe", "\"" + path + "\"");
            else if (File.Exists(path))
                Process.Start("explorer.exe", "/select,\"" + path + "\"");
        }

        public static Tuple<int, int> MoveFilesToRecycleBin(IEnumerable<string> paths, IntPtr owner)
        {
            int ok = 0;
            int fail = 0;
            foreach (string p in paths)
            {
                if (IsProtectedPath(p) || !(File.Exists(p) || Directory.Exists(p))) { fail++; continue; }
                var op = new SHFILEOPSTRUCT
                {
                    hwnd = owner,
                    wFunc = FO_DELETE,
                    pFrom = p + "\0",
                    fFlags = (ushort)(FOF_ALLOWUNDO | FOF_NOCONFIRMATION | FOF_WANTNUKEWARNING | FOF_SILENT | FOF_NOERRORUI)
                };
                int hr = SHFileOperation(ref op);
                if (hr == 0 && !op.fAnyOperationsAborted && !File.Exists(p) && !Directory.Exists(p)) ok++;
                else fail++;
            }
            return Tuple.Create(ok, fail);
        }

        public static void LaunchUninstaller(InstalledItem item)
        {
            string cmd = item.UninstallCommand;
            if (string.IsNullOrWhiteSpace(cmd)) cmd = "ms-settings:appsfeatures";

            if (item.IsUriUninstall || cmd.StartsWith("ms-settings:", StringComparison.OrdinalIgnoreCase))
            {
                Process.Start(new ProcessStartInfo(cmd) { UseShellExecute = true });
                return;
            }

            var parts = Launcher.SplitCommand(cmd);
            string args = parts.Item2;
            // msiexec /I abre "reparar o modificar"; /X es desinstalar.
            if (Path.GetFileNameWithoutExtension(parts.Item1).Equals("msiexec", StringComparison.OrdinalIgnoreCase))
                args = Regex.Replace(args, @"/I\s*(?=\{)", "/X", RegexOptions.IgnoreCase);
            Process.Start(new ProcessStartInfo(parts.Item1, args) { UseShellExecute = true });
        }

        public static bool EmptyRecycleBin()
        {
            return SHEmptyRecycleBin(IntPtr.Zero, null, SHERB_NOCONFIRMATION | SHERB_NOPROGRESSUI | SHERB_NOSOUND) == 0;
        }
    }
}
