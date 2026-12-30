using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Security.Cryptography;
using System.Threading;
using Microsoft.Win32;

namespace EspacioLimpio
{
    public static class SystemTools
    {
        // --- Limpieza ---
        public static List<CleanTarget> GetCleanTargets()
        {
            string local = Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData);
            Func<string, string> inLocal = p => Path.Combine(local, p);

            var browser = new List<string>();
            foreach (string b in new[] { @"Google\Chrome\User Data", @"Microsoft\Edge\User Data", @"BraveSoftware\Brave-Browser\User Data", @"Vivaldi\User Data" })
                foreach (string profile in SubDirs(inLocal(b)))
                    browser.AddRange(new[] { "Cache", "Code Cache", "GPUCache" }.Select(c => Path.Combine(profile, c)));
            browser.AddRange(SubDirs(inLocal(@"Mozilla\Firefox\Profiles")).Select(p => Path.Combine(p, "cache2")));

            var targets = new List<CleanTarget>
            {
                new CleanTarget { Key = "temp", Glyph = "\uE9F5", Title = "Archivos temporales", MinAgeHours = 24, ActionLabel = "Limpiar",
                    Detail = "Restos de programas en tu carpeta TEMP. Se respeta lo creado en las últimas 24 horas.",
                    Paths = new List<string> { Path.GetTempPath() } },
                new CleanTarget { Key = "browser", Glyph = "\uE774", Title = "Caché de navegadores", ActionLabel = "Limpiar",
                    Detail = "Chrome, Edge, Brave, Vivaldi y Firefox. Conserva contraseñas, historial y sesiones.", Paths = browser },
                new CleanTarget { Key = "shaders", Glyph = "\uE7F4", Title = "Caché de sombreadores", ActionLabel = "Limpiar",
                    Detail = "La tarjeta gráfica la vuelve a crear. La primera partida de cada juego puede tardar más en cargar.",
                    Paths = new List<string> { inLocal(@"NVIDIA\DXCache"), inLocal(@"NVIDIA\GLCache"), inLocal(@"AMD\DxCache"), inLocal(@"AMD\DxcCache"), inLocal("D3DSCache") } },
                new CleanTarget { Key = "dumps", Glyph = "\uE9D9", Title = "Informes de errores", ActionLabel = "Limpiar",
                    Detail = "Volcados que Windows guarda cuando un programa se cierra solo.",
                    Paths = new List<string> { inLocal("CrashDumps"), inLocal(@"Microsoft\Windows\WER\ReportArchive"), inLocal(@"Microsoft\Windows\WER\ReportQueue") } }
            };
            foreach (var t in targets)
            {
                DateTime limit = DateTime.UtcNow.AddHours(-t.MinAgeHours);
                t.Bytes = t.Paths.Sum(p => CleanFolder(p, limit, true));
            }
            targets.Add(new CleanTarget { Key = "bin", Glyph = "\uE74D", Title = "Papelera de reciclaje", ActionLabel = "Vaciar",
                Detail = "Vaciarla es definitivo: no podrás recuperar lo que contiene.", Bytes = ScannerEngine.GetRecycleBinBytes() });
            return targets;
        }

        private static IEnumerable<string> SubDirs(string dir)
        {
            try { return Directory.Exists(dir) ? Directory.GetDirectories(dir) : new string[0]; }
            catch { return new string[0]; }
        }

        // Devuelve los bytes liberados (o que se liberarían, con dryRun). Los archivos en uso se saltan.
        public static long CleanFolder(string dir, DateTime olderThanUtc, bool dryRun)
        {
            long freed = 0;
            try
            {
                var di = new DirectoryInfo(dir);
                if (!di.Exists || (di.Attributes & FileAttributes.ReparsePoint) != 0) return 0;
                foreach (var f in di.GetFiles())
                {
                    try
                    {
                        if (f.LastWriteTimeUtc >= olderThanUtc || f.CreationTimeUtc >= olderThanUtc) continue;
                        long size = f.Length;
                        if (!dryRun) f.Delete();
                        freed += size;
                    }
                    catch { }
                }
                foreach (var sub in di.GetDirectories())
                {
                    if ((sub.Attributes & FileAttributes.ReparsePoint) != 0) continue;
                    bool old = sub.LastWriteTimeUtc < olderThanUtc;
                    freed += CleanFolder(sub.FullName, olderThanUtc, dryRun);
                    if (!dryRun && old)
                    {
                        try { sub.Delete(); } catch { } // solo borra si ha quedado vacía
                    }
                }
            }
            catch { }
            return freed;
        }

        // --- Duplicados ---
        public static List<DuplicateGroup> FindDuplicates(IEnumerable<LargeFileItem> files, CancellationToken ct, Action<string> onProgress)
        {
            return files.GroupBy(f => f.SizeBytes).Where(g => g.Count() > 1)
                .SelectMany(g => g.GroupBy(f => Hash(f, 64 * 1024, ct, null)).Where(h => h.Key != null && h.Count() > 1))
                .SelectMany(g => g.GroupBy(f => Hash(f, long.MaxValue, ct, onProgress)).Where(h => h.Key != null && h.Count() > 1))
                .Select(g => new DuplicateGroup
                {
                    Files = g.OrderBy(f => f.ModifiedDate).Select(f => new LargeFileItem
                    {
                        FullPath = f.FullPath, Name = f.Name, DirectoryPath = f.DirectoryPath, Category = f.Category,
                        CategoryLabel = f.CategoryLabel, SizeBytes = f.SizeBytes, ModifiedDate = f.ModifiedDate
                    }).ToList()
                })
                .OrderByDescending(g => g.WastedBytes).ToList();
        }

        private static string Hash(LargeFileItem file, long maxBytes, CancellationToken ct, Action<string> onProgress)
        {
            if (onProgress != null) onProgress(file.FullPath);
            try
            {
                using (var sha = SHA256.Create())
                using (var s = new FileStream(file.FullPath, FileMode.Open, FileAccess.Read, FileShare.ReadWrite | FileShare.Delete))
                {
                    var buf = new byte[1 << 20];
                    long left = maxBytes;
                    int n;
                    while (left > 0 && (n = s.Read(buf, 0, (int)Math.Min(buf.Length, left))) > 0)
                    {
                        ct.ThrowIfCancellationRequested();
                        sha.TransformBlock(buf, 0, n, null, 0);
                        left -= n;
                    }
                    sha.TransformFinalBlock(buf, 0, 0);
                    return BitConverter.ToString(sha.Hash);
                }
            }
            catch (IOException) { return null; }
            catch (UnauthorizedAccessException) { return null; }
        }

        // --- Programas de arranque (mismo interruptor que el Administrador de tareas) ---
        private const string RunKey = @"Software\Microsoft\Windows\CurrentVersion\Run";
        private const string RunKey32 = @"Software\WOW6432Node\Microsoft\Windows\CurrentVersion\Run";
        private const string Approved = @"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\";

        public static List<StartupItem> GetStartupItems()
        {
            var list = new List<StartupItem>();
            AddRunKey(list, false, RunKey, Approved + "Run", "Solo tu usuario");
            AddRunKey(list, true, RunKey, Approved + "Run", "Todos los usuarios");
            AddRunKey(list, true, RunKey32, Approved + "Run32", "Todos los usuarios");
            AddFolder(list, false, Environment.SpecialFolder.Startup, "Carpeta Inicio");
            AddFolder(list, true, Environment.SpecialFolder.CommonStartup, "Carpeta Inicio común");
            foreach (var i in list)
                using (var k = Root(i.IsMachine).OpenSubKey(i.ApprovedKey))
                {
                    var state = k == null ? null : k.GetValue(i.ValueName) as byte[];
                    i.Enabled = state == null || state.Length == 0 || (state[0] & 1) == 0;
                }
            return list.OrderBy(i => i.Name, StringComparer.CurrentCultureIgnoreCase).ToList();
        }

        private static RegistryKey Root(bool machine) { return machine ? Registry.LocalMachine : Registry.CurrentUser; }

        private static void AddRunKey(List<StartupItem> list, bool machine, string key, string approved, string source)
        {
            using (var k = Root(machine).OpenSubKey(key))
            {
                if (k == null) return;
                foreach (string name in k.GetValueNames().Where(n => n != ""))
                    list.Add(new StartupItem { Name = name, ValueName = name, Command = Convert.ToString(k.GetValue(name)), Source = source, IsMachine = machine, ApprovedKey = approved });
            }
        }

        private static void AddFolder(List<StartupItem> list, bool machine, Environment.SpecialFolder folder, string source)
        {
            string dir = Environment.GetFolderPath(folder);
            if (!Directory.Exists(dir)) return;
            foreach (string f in Directory.GetFiles(dir).Where(f => Path.GetFileName(f) != "desktop.ini"))
                list.Add(new StartupItem { Name = Path.GetFileNameWithoutExtension(f), ValueName = Path.GetFileName(f), Command = f, Source = source, IsMachine = machine, ApprovedKey = Approved + "StartupFolder" });
        }

        public static void SetStartupEnabled(StartupItem item, bool enabled)
        {
            var state = new byte[12];
            state[0] = (byte)(enabled ? 2 : 3);
            if (!enabled) BitConverter.GetBytes(DateTime.UtcNow.ToFileTimeUtc()).CopyTo(state, 4);
            using (var k = Root(item.IsMachine).CreateSubKey(item.ApprovedKey))
                k.SetValue(item.ValueName, state, RegistryValueKind.Binary);
            item.Enabled = enabled;
        }

        // --- Arranque de la propia aplicación ---
        public static bool StartsWithWindows
        {
            get { using (var k = Registry.CurrentUser.OpenSubKey(RunKey)) return k != null && k.GetValue("EspacioLimpio") != null; }
        }

        public static void SetStartsWithWindows(string exe, bool enabled)
        {
            using (var k = Registry.CurrentUser.CreateSubKey(RunKey))
            {
                if (enabled) k.SetValue("EspacioLimpio", "\"" + exe + "\" --segundo-plano");
                else k.DeleteValue("EspacioLimpio", false);
            }
        }
    }
}
