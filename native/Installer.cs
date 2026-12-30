using System;
using System.Diagnostics;
using System.IO;
using System.Reflection;
using System.Threading;
using System.Windows;
using System.Windows.Controls;
using Microsoft.Win32;

namespace Freeblock
{
    // Instalación por usuario: no pide permisos de administrador y aparece en Aplicaciones instaladas.
    public static class Installer
    {
        private const string UninstallKey = @"Software\Microsoft\Windows\CurrentVersion\Uninstall\Freeblock";
        private static readonly string Dir = Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData), @"Programs\Freeblock");
        private static readonly string Exe = Path.Combine(Dir, "Freeblock.exe");
        private static readonly string StartLink = Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.Programs), "Freeblock.lnk");
        private static readonly string DesktopLink = Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.DesktopDirectory), "Freeblock.lnk");

        public static void Run(bool silent)
        {
            if (silent) { Install(false, false); return; }

            var app = new Application { Resources = (ResourceDictionary)Theme.LoadXaml("Estilos.xaml") };
            Theme.Apply(app.Resources, Theme.Palettes[0], "panel");
            var desktop = new CheckBox { Content = "Crear un acceso directo en el escritorio", IsChecked = true, Margin = new Thickness(0, 0, 0, 12) };
            var startup = new CheckBox { Content = "Iniciar con Windows, en segundo plano", IsChecked = SystemTools.StartsWithWindows, Margin = new Thickness(0, 0, 0, 28) };
            var button = new Button { Content = File.Exists(Exe) ? "Actualizar" : "Instalar", Style = (Style)app.Resources["BtnAcento"], FontSize = 16, Padding = new Thickness(30, 11, 30, 11), HorizontalAlignment = HorizontalAlignment.Left, IsDefault = true };
            var note = new TextBlock { Style = (Style)app.Resources["TextoTenue"], Margin = new Thickness(0, 14, 0, 0) };
            var panel = new StackPanel { Margin = new Thickness(36, 30, 36, 30) };
            panel.Children.Add(new TextBlock { Text = "Freeblock", Style = (Style)app.Resources["Titulo"], FontSize = 34 });
            panel.Children.Add(new TextBlock { Text = "Tus juegos y el espacio de tu disco en un solo sitio. Se instala solo para tu usuario, sin permisos de administrador.", Style = (Style)app.Resources["TextoTenue"], FontSize = 14, Margin = new Thickness(0, 6, 0, 28) });
            panel.Children.Add(desktop);
            panel.Children.Add(startup);
            panel.Children.Add(button);
            panel.Children.Add(note);

            var window = new Window { Title = "Instalar Freeblock", Content = panel, Width = 500, SizeToContent = SizeToContent.Height, ResizeMode = ResizeMode.CanMinimize, WindowStartupLocation = WindowStartupLocation.CenterScreen };
            window.SetResourceReference(Control.BackgroundProperty, "Fondo");
            button.Click += (s, e) =>
            {
                try
                {
                    Install(desktop.IsChecked == true, startup.IsChecked == true);
                    Process.Start(Exe);
                    window.Close();
                }
                catch (Exception ex) { note.Text = "No se pudo instalar: " + ex.Message; }
            };
            app.Run(window);
        }

        private static void Install(bool desktop, bool startup)
        {
            CloseRunning();
            Directory.CreateDirectory(Dir);
            string source = Assembly.GetExecutingAssembly().Location;
            CopyWithRetry(source, Exe);
            CreateLink(StartLink);
            if (desktop) CreateLink(DesktopLink);
            SystemTools.SetStartsWithWindows(Exe, startup);

            using (var k = Registry.CurrentUser.CreateSubKey(UninstallKey))
            {
                k.SetValue("DisplayName", "Freeblock");
                k.SetValue("DisplayVersion", Assembly.GetExecutingAssembly().GetName().Version.ToString(3));
                k.SetValue("Publisher", "Freeblock");
                k.SetValue("DisplayIcon", Exe);
                k.SetValue("InstallLocation", Dir);
                k.SetValue("InstallDate", DateTime.Now.ToString("yyyyMMdd"));
                k.SetValue("EstimatedSize", (int)(new FileInfo(Exe).Length / 1024), RegistryValueKind.DWord);
                k.SetValue("UninstallString", "\"" + Exe + "\" --desinstalar");
                k.SetValue("QuietUninstallString", "\"" + Exe + "\" --desinstalar --silencioso");
                k.SetValue("NoModify", 1, RegistryValueKind.DWord);
                k.SetValue("NoRepair", 1, RegistryValueKind.DWord);
            }
        }

        private static void CloseRunning()
        {
            EventWaitHandle exit;
            if (!EventWaitHandle.TryOpenExisting(Program.ExitEvent, out exit)) return;
            using (exit) exit.Set();
        }

        // La versión anterior puede tardar un momento en cerrarse y soltar su archivo.
        private static void CopyWithRetry(string source, string target)
        {
            for (int i = 0; ; i++)
            {
                try { File.Copy(source, target, true); return; }
                catch (IOException) { if (i == 20) throw; Thread.Sleep(250); }
            }
        }

        private static void CreateLink(string path)
        {
            dynamic shell = Activator.CreateInstance(Type.GetTypeFromProgID("WScript.Shell"));
            dynamic link = shell.CreateShortcut(path);
            link.TargetPath = Exe;
            link.WorkingDirectory = Dir;
            link.Description = "Juegos y espacio en disco";
            link.Save();
        }

        public static void Uninstall(bool silent)
        {
            if (!silent)
            {
                if (MessageBox.Show("¿Desinstalar Freeblock de este PC?", "Freeblock", MessageBoxButton.OKCancel, MessageBoxImage.Question) != MessageBoxResult.OK) return;
                if (Directory.Exists(AppSettings.Folder) &&
                    MessageBox.Show("¿Borrar también tus favoritos, juegos añadidos y horas registradas?", "Freeblock", MessageBoxButton.YesNo, MessageBoxImage.Question, MessageBoxResult.No) == MessageBoxResult.Yes)
                {
                    Directory.Delete(AppSettings.Folder, true);
                    // Si no, al reinstalar volverían los ajustes del nombre anterior.
                    if (Directory.Exists(AppSettings.OldFolder)) Directory.Delete(AppSettings.OldFolder, true);
                }
            }
            CloseRunning();
            File.Delete(StartLink);
            File.Delete(DesktopLink);
            SystemTools.SetStartsWithWindows(Exe, false);
            Registry.CurrentUser.DeleteSubKeyTree(UninstallKey, false);

            // Un .exe no puede borrarse a sí mismo: lo hace cmd cuando este proceso ya ha terminado. rd sin /s solo quita la carpeta vacía.
            Process.Start(new ProcessStartInfo("cmd.exe", "/c ping -n 4 127.0.0.1 >nul & del \"" + Exe + "\" & rd \"" + Dir + "\"")
            { UseShellExecute = false, CreateNoWindow = true, WorkingDirectory = Path.GetTempPath() });
        }
    }
}
