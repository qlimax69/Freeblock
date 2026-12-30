using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.IO;
using System.Linq;
using System.Runtime.InteropServices;
using System.Security.Cryptography;
using System.Text;
using System.Text.RegularExpressions;

namespace EspacioLimpio
{
    public static class Launcher
    {
        private static readonly Regex HelperExe = new Regex(
            @"(unins|uninst|setup|install|crash|redist|vc_|dxsetup|report|helper|update|\\package cache\\|\\windows\\)",
            RegexOptions.IgnoreCase | RegexOptions.Compiled);

        private static bool IsUsableExe(string path)
        {
            return !string.IsNullOrEmpty(path) && path.EndsWith(".exe", StringComparison.OrdinalIgnoreCase)
                && !HelperExe.IsMatch(path) && File.Exists(path);
        }

        public static void Launch(InstalledItem item)
        {
            var info = new ProcessStartInfo(item.LaunchTarget, item.LaunchArgs ?? "") { UseShellExecute = true };
            if (File.Exists(item.LaunchTarget)) info.WorkingDirectory = Path.GetDirectoryName(item.LaunchTarget);
            using (Process.Start(info)) { }
        }

        // Deduce cómo arrancar un programa a partir de su entrada de desinstalación.
        public static void ResolveRegistryTarget(InstalledItem item, string registryKey)
        {
            var ubisoft = Regex.Match(registryKey, @"^Uplay Install (\d+)$", RegexOptions.IgnoreCase);
            var riot = Regex.Match(item.UninstallCommand, @"--uninstall-product=(\S+)\s+--uninstall-patchline=(\S+)");

            // Tarkov se niega a arrancar si no lo abre su propio lanzador.
            string bsg = Path.Combine(item.InstallLocation ?? "", @"..\BsgLauncher\BsgLauncher.exe");

            if (item.SteamAppId != null)
                item.LaunchTarget = "steam://rungameid/" + item.SteamAppId;
            else if (ubisoft.Success)
                item.LaunchTarget = "uplay://launch/" + ubisoft.Groups[1].Value + "/0";
            else if (riot.Success)
            {
                item.LaunchTarget = SplitCommand(item.UninstallCommand).Item1;
                item.LaunchArgs = "--launch-product=" + riot.Groups[1].Value + " --launch-patchline=" + riot.Groups[2].Value;
            }
            else if (item.IsGame && item.HasLocation && File.Exists(bsg))
                item.LaunchTarget = Path.GetFullPath(bsg);
            else if (IsUsableExe(item.IconPath))
                item.LaunchTarget = item.IconPath;
            else if (item.IsGame)
                item.LaunchTarget = FindMainExe(item.InstallLocation, 3);
        }

        // shortcut: supone que el .exe más grande es el juego; si falla en alguno, el usuario puede añadirlo a mano.
        public static string FindMainExe(string dir, int depth)
        {
            var found = new List<FileInfo>();
            CollectExes(dir, depth, found);
            var best = found.OrderByDescending(f => f.Length).FirstOrDefault();
            return best == null ? null : best.FullName;
        }

        private static void CollectExes(string dir, int depth, List<FileInfo> found)
        {
            if (depth < 0 || string.IsNullOrEmpty(dir) || !Directory.Exists(dir)) return;
            try
            {
                var di = new DirectoryInfo(dir);
                found.AddRange(di.GetFiles("*.exe").Where(f => !HelperExe.IsMatch(f.Name)));
                foreach (var sub in di.GetDirectories()) CollectExes(sub.FullName, depth - 1, found);
            }
            catch { }
        }

        // Separa "ejecutable" y "argumentos", también cuando la ruta lleva espacios y no trae comillas.
        public static Tuple<string, string> SplitCommand(string command)
        {
            command = command.Trim();
            var m = Regex.Match(command, "^\"([^\"]+)\"\\s*(.*)$", RegexOptions.Singleline);
            if (!m.Success) m = Regex.Match(command, @"^(.+?\.(?:exe|cmd|bat|msi))(?=\s|$)\s*(.*)$", RegexOptions.IgnoreCase | RegexOptions.Singleline);
            if (!m.Success) m = Regex.Match(command, @"^(\S+)\s*(.*)$", RegexOptions.Singleline);
            return Tuple.Create(m.Groups[1].Value, m.Groups[2].Value);
        }

        // Nombre de familia de un paquete de la Store: SHA-256 del editor, 8 bytes en base32 de 13 caracteres.
        public static string PackageFamilyName(string name, string publisher)
        {
            byte[] hash;
            using (var sha = SHA256.Create()) hash = sha.ComputeHash(Encoding.Unicode.GetBytes(publisher));
            string bits = string.Concat(hash.Take(8).Select(b => Convert.ToString(b, 2).PadLeft(8, '0'))) + "0";
            const string alphabet = "0123456789abcdefghjkmnpqrstvwxyz";
            var id = new StringBuilder();
            for (int i = 0; i < 65; i += 5) id.Append(alphabet[Convert.ToInt32(bits.Substring(i, 5), 2)]);
            return name + "_" + id;
        }

        // --- Juegos en marcha ---
        [DllImport("kernel32.dll", SetLastError = true)]
        private static extern IntPtr OpenProcess(uint access, bool inherit, int pid);

        [DllImport("kernel32.dll")]
        private static extern bool CloseHandle(IntPtr handle);

        [DllImport("kernel32.dll", CharSet = CharSet.Unicode, SetLastError = true)]
        private static extern bool QueryFullProcessImageName(IntPtr handle, uint flags, StringBuilder name, ref int size);

        private const uint PROCESS_QUERY_LIMITED_INFORMATION = 0x1000;

        public static List<string> RunningExePaths()
        {
            var paths = new List<string>();
            foreach (var p in Process.GetProcesses())
            {
                using (p)
                {
                    IntPtr h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, p.Id);
                    if (h == IntPtr.Zero) continue;
                    var sb = new StringBuilder(1024);
                    int size = sb.Capacity;
                    if (QueryFullProcessImageName(h, 0, sb, ref size)) paths.Add(sb.ToString());
                    CloseHandle(h);
                }
            }
            return paths;
        }

        public static bool IsRunning(InstalledItem game, List<string> exePaths)
        {
            // Añadido a mano: solo cuenta su .exe, porque puede estar en una carpeta compartida con otros programas.
            if (game.IsManual || !game.HasLocation) return File.Exists(game.LaunchTarget) && exePaths.Contains(game.LaunchTarget, StringComparer.OrdinalIgnoreCase);
            string root = game.InstallLocation.TrimEnd('\\') + "\\";
            return root.Length > 4 && exePaths.Any(p => p.StartsWith(root, StringComparison.OrdinalIgnoreCase));
        }
    }
}
