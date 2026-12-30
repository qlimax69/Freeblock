using System;
using System.IO;
using System.Linq;
using System.Reflection;
using System.Runtime.Versioning;
using System.Threading;
using System.Windows;

[assembly: AssemblyTitle("Freeblock")]
[assembly: AssemblyProduct("Freeblock")]
[assembly: AssemblyVersion("2.0.0.0")]
[assembly: AssemblyFileVersion("2.0.0.0")]
[assembly: TargetFramework(".NETFramework,Version=v4.8")]

namespace Freeblock
{
    public static class Program
    {
        public const string ShowEvent = @"Local\Freeblock.Mostrar";
        public const string ExitEvent = @"Local\Freeblock.Salir";

        [STAThread]
        public static void Main(string[] args)
        {
            bool silent = args.Contains("--silencioso");
            if (args.Contains("--desinstalar")) { Installer.Uninstall(silent); return; }
            // El instalador es este mismo programa con "Setup" en el nombre.
            if (Path.GetFileName(Assembly.GetExecutingAssembly().Location).IndexOf("setup", StringComparison.OrdinalIgnoreCase) >= 0)
            {
                Installer.Run(silent);
                return;
            }

            bool first;
            using (var show = new EventWaitHandle(false, EventResetMode.AutoReset, ShowEvent, out first))
            using (var exit = new EventWaitHandle(false, EventResetMode.AutoReset, ExitEvent))
            {
                if (!first) { show.Set(); return; } // ya está abierto: que aparezca esa ventana

                var app = new Application { ShutdownMode = ShutdownMode.OnExplicitShutdown };
                app.Resources = (ResourceDictionary)Theme.LoadXaml("Estilos.xaml");
                var window = new MainWindow();
                ThreadPool.RegisterWaitForSingleObject(show, (s, t) => app.Dispatcher.BeginInvoke(new Action(window.Reveal)), null, -1, false);
                ThreadPool.RegisterWaitForSingleObject(exit, (s, t) => app.Dispatcher.BeginInvoke(new Action(window.Exit)), null, -1, false);
                if (!args.Contains("--segundo-plano")) window.Show();
                app.Run();
            }
        }
    }
}
