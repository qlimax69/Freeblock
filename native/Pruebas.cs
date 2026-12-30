using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Threading;
using System.Windows;

namespace EspacioLimpio
{
    // Se ejecuta con probar.bat. Solo toca una carpeta propia dentro de TEMP.
    public static class Pruebas
    {
        private static int _failed;

        private static void Check(string name, bool ok)
        {
            Console.WriteLine((ok ? "  bien   " : "  FALLA  ") + name);
            if (!ok) _failed++;
        }

        private static string Write(string path, string text, int ageHours)
        {
            Directory.CreateDirectory(Path.GetDirectoryName(path));
            File.WriteAllText(path, text);
            var t = DateTime.UtcNow.AddHours(-ageHours);
            File.SetCreationTimeUtc(path, t);
            File.SetLastWriteTimeUtc(path, t);
            return path;
        }

        [STAThread]
        public static int Main()
        {
            string dir = Path.Combine(Path.GetTempPath(), "EspacioLimpio.pruebas." + Guid.NewGuid().ToString("N"));
            Directory.CreateDirectory(dir);
            try
            {
                var c = Launcher.SplitCommand(@"C:\Program Files (x86)\Steam\uninstall.exe /S");
                Check("ruta con espacios sin comillas", c.Item1 == @"C:\Program Files (x86)\Steam\uninstall.exe" && c.Item2 == "/S");
                c = Launcher.SplitCommand("\"C:\\Riot Games\\Riot Client\\RiotClientServices.exe\" --uninstall-product=x");
                Check("ruta entre comillas", c.Item1.EndsWith("RiotClientServices.exe") && c.Item2 == "--uninstall-product=x");
                c = Launcher.SplitCommand("MsiExec.exe /I{41D9BD44}");
                Check("msiexec", c.Item1 == "MsiExec.exe" && c.Item2 == "/I{41D9BD44}");

                Check("familia de paquete de la Store", Launcher.PackageFamilyName("Microsoft.WindowsCalculator",
                    "CN=Microsoft Corporation, O=Microsoft Corporation, L=Redmond, S=Washington, C=US") == "Microsoft.WindowsCalculator_8wekyb3d8bbwe");

                var riot = new InstalledItem { UninstallCommand = "\"C:\\Riot Games\\Riot Client\\RiotClientServices.exe\" --uninstall-product=valorant --uninstall-patchline=live", IsGame = true };
                Launcher.ResolveRegistryTarget(riot, "Riot Game valorant.live");
                Check("lanzar juego de Riot", riot.LaunchArgs == "--launch-product=valorant --launch-patchline=live");
                var ubi = new InstalledItem { UninstallCommand = "", IsGame = true };
                Launcher.ResolveRegistryTarget(ubi, "Uplay Install 635");
                Check("lanzar juego de Ubisoft", ubi.LaunchTarget == "uplay://launch/635/0");

                var exes = new List<string> { @"D:\Juegos\Uno\bin\uno.exe" };
                Check("juego en marcha", Launcher.IsRunning(new InstalledItem { InstallLocation = @"D:\Juegos\Uno\" }, exes)
                    && !Launcher.IsRunning(new InstalledItem { InstallLocation = @"D:\Juegos\Un" }, exes)
                    && !Launcher.IsRunning(new InstalledItem { InstallLocation = @"D:\Juegos\Uno\bin", IsManual = true, LaunchTarget = @"D:\Juegos\Uno\bin\otro.exe" }, exes));

                var minutes = new Dictionary<string, int>();
                ScannerEngine.ParseSteamPlaytimes("\"730\" { \"LastPlayed\" \"1\" \"Playtime\" \"48834\" \"cloud\" { \"x\" \"1\" } } \"10\" { \"LastPlayed\" \"0\" }", minutes);
                Check("horas de Steam", minutes.Count == 1 && minutes["730"] == 48834);

                string win = Environment.GetFolderPath(Environment.SpecialFolder.Windows);
                Check("rutas protegidas", ScannerEngine.IsProtectedPath(win + @"\notepad.exe") && ScannerEngine.IsProtectedPath(@"D:\pagefile.sys")
                    && ScannerEngine.IsProtectedPath(@"C:\") && !ScannerEngine.IsProtectedPath(@"D:\Windows películas\a.mkv"));

                var weights = new List<double> { 600, 300, 200, 90, 40, 5 };
                var area = new Rect(0, 0, 800, 500);
                var rects = TreemapPanel.Arrange(weights, area);
                double unit = area.Width * area.Height / weights.Sum();
                Check("mapa: áreas proporcionales", rects.Select((r, i) => Math.Abs(r.Width * r.Height - weights[i] * unit)).Max() < 0.01);
                Check("mapa: nada se sale", rects.All(r => r.Left >= -0.01 && r.Top >= -0.01 && r.Right <= 800.01 && r.Bottom <= 500.01));

                string old = Write(Path.Combine(dir, @"tmp\vieja\a.tmp"), "12345", 48);
                Directory.SetLastWriteTimeUtc(Path.GetDirectoryName(old), DateTime.UtcNow.AddHours(-48));
                string recent = Write(Path.Combine(dir, @"tmp\b.tmp"), "123", 1);
                DateTime limit = DateTime.UtcNow.AddHours(-24);
                Check("limpieza: calcular no borra", SystemTools.CleanFolder(Path.Combine(dir, "tmp"), limit, true) == 5 && File.Exists(old));
                Check("limpieza: respeta lo reciente", SystemTools.CleanFolder(Path.Combine(dir, "tmp"), limit, false) == 5 && !File.Exists(old)
                    && !Directory.Exists(Path.GetDirectoryName(old)) && File.Exists(recent));

                Write(Path.Combine(dir, @"dup\1.bin"), "contenido A", 72);
                Write(Path.Combine(dir, @"dup\2.bin"), "contenido A", 1);
                Write(Path.Combine(dir, @"dup\3.bin"), "contenido B", 1);
                var scan = ScannerEngine.ScanTargets(new List<string> { Path.Combine(dir, "dup") }, 1, CancellationToken.None, null);
                var dups = SystemTools.FindDuplicates(scan.Files, CancellationToken.None, null);
                Check("duplicados por contenido, antiguo primero", dups.Count == 1 && dups[0].Files.Count == 2 && dups[0].Files[0].Name == "1.bin");

                ScannerEngine.MarkOwners(scan.Files, new[] { new InstalledItem { Name = "Juego", InstallLocation = Path.Combine(dir, "dup") } });
                Check("archivos de un juego no se ofrecen para borrar", scan.Files.All(f => !f.CanRecycle && f.Owner == "Juego"));
            }
            finally { Directory.Delete(dir, true); }
            Console.WriteLine(_failed == 0 ? "Todo bien." : _failed + " pruebas fallan.");
            return _failed;
        }
    }
}
