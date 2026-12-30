using System;
using System.Collections.Generic;
using System.ComponentModel;
using System.IO;
using System.Windows;
using System.Windows.Interop;
using System.Windows.Media;
using System.Windows.Media.Imaging;

namespace EspacioLimpio
{
    public class Observable : INotifyPropertyChanged
    {
        public event PropertyChangedEventHandler PropertyChanged;

        protected void Raise(string property)
        {
            if (PropertyChanged != null) PropertyChanged(this, new PropertyChangedEventArgs(property));
        }
    }

    public class DriveItem
    {
        public string Letter { get; set; }
        public string Root { get; set; }
        public string Label { get; set; }
        public string FileSystem { get; set; }
        public long TotalBytes { get; set; }
        public long UsedBytes { get; set; }
        public long FreeBytes { get; set; }
        public double UsedPercent { get; set; }

        public string DisplayTitle { get { return string.Format("{0} ({1})", string.IsNullOrEmpty(Label) ? "Disco local" : Label, Letter); } }
        public string UsedText { get { return FormatHelper.FormatBytes(UsedBytes); } }
        public string FreeText { get { return FormatHelper.FormatBytes(FreeBytes); } }
        public string TotalText { get { return FormatHelper.FormatBytes(TotalBytes); } }
        public string PercentText { get { return string.Format("{0:0.0}% usado", UsedPercent); } }
    }

    public class InstalledItem : Observable
    {
        public string Name { get; set; }
        public string Platform { get; set; }
        public string Publisher { get; set; }
        public string Version { get; set; }
        public long SizeBytes { get; set; }
        public string InstallLocation { get; set; }
        public string UninstallCommand { get; set; }
        public bool IsUriUninstall { get; set; }
        public string InstallDate { get; set; }
        public bool IsGame { get; set; }

        // URI (steam://, shell:AppsFolder\...) o ruta a un .exe
        public string LaunchTarget { get; set; }
        public string LaunchArgs { get; set; }
        public string SteamAppId { get; set; }
        public string IconPath { get; set; }
        public string CoverPath { get; set; }
        public string HeroPath { get; set; }
        public bool IsManual { get; set; }
        public int PlayMinutes { get; set; }
        public DateTime? LastPlayed { get; set; }

        private bool _isFavorite;
        public bool IsFavorite { get { return _isFavorite; } set { _isFavorite = value; Raise("IsFavorite"); } }

        private bool _isRunning;
        public bool IsRunning { get { return _isRunning; } set { if (_isRunning != value) { _isRunning = value; Raise("IsRunning"); } } }

        public string Id { get { return Platform + "|" + Name; } }
        public bool CanLaunch { get { return !string.IsNullOrEmpty(LaunchTarget); } }
        public string LaunchLabel { get { return IsGame ? "Jugar" : "Abrir"; } }

        public string PlayText
        {
            get
            {
                if (PlayMinutes <= 0) return "Sin horas registradas";
                return PlayMinutes < 60 ? PlayMinutes + " min jugados" : string.Format("{0:N0} h jugadas", PlayMinutes / 60.0);
            }
        }

        public string LastPlayedText
        {
            get
            {
                if (LastPlayed == null) return "Sin partidas registradas";
                int days = (DateTime.Today - LastPlayed.Value.Date).Days;
                if (days <= 0) return "Jugado hoy";
                if (days == 1) return "Jugado ayer";
                if (days < 60) return "Jugado hace " + days + " días";
                if (days < 730) return "Jugado hace " + days / 30 + " meses";
                return "Jugado hace " + days / 365 + " años";
            }
        }

        public string UsageText { get { return IsGame ? PlayText + "  ·  " + LastPlayedText : (Publisher ?? "") + (string.IsNullOrEmpty(Version) ? "" : "  ·  " + Version); } }

        public void Refresh() { Raise(""); }

        private ImageSource _cover, _hero, _icon;
        public ImageSource Cover { get { return _cover ?? (_cover = LoadImage(CoverPath, 320)); } }
        public ImageSource Hero { get { return _hero ?? (_hero = LoadImage(HeroPath, 1600)); } }
        public ImageSource Icon { get { return _icon ?? (_icon = LoadIcon(IconPath)); } }

        // Las imágenes se piden desde bindings IsAsync: se congelan para poder cruzar de hilo.
        private static ImageSource LoadImage(string path, int width)
        {
            if (string.IsNullOrEmpty(path) || !File.Exists(path)) return null;
            try
            {
                var img = new BitmapImage();
                img.BeginInit();
                img.CacheOption = BitmapCacheOption.OnLoad;
                img.DecodePixelWidth = width;
                img.UriSource = new Uri(path);
                img.EndInit();
                img.Freeze();
                return img;
            }
            catch { return null; }
        }

        private static ImageSource LoadIcon(string path)
        {
            if (path != null && path.EndsWith(".jpg", StringComparison.OrdinalIgnoreCase)) return LoadImage(path, 48);
            if (string.IsNullOrEmpty(path) || !File.Exists(path)) return null;
            try
            {
                using (var ico = System.Drawing.Icon.ExtractAssociatedIcon(path))
                {
                    var src = Imaging.CreateBitmapSourceFromHIcon(ico.Handle, Int32Rect.Empty, BitmapSizeOptions.FromEmptyOptions());
                    src.Freeze();
                    return src;
                }
            }
            catch { return null; }
        }

        public string SizeText { get { return SizeBytes > 0 ? FormatHelper.FormatBytes(SizeBytes) : "N/D"; } }
        public string Subtitle
        {
            get
            {
                string baseInfo = !string.IsNullOrEmpty(InstallLocation) ? InstallLocation : (Publisher ?? "Desconocido");
                return string.IsNullOrEmpty(InstallDate) ? baseInfo : baseInfo + "  ·  " + InstallDate;
            }
        }
        public bool HasLocation { get { return !string.IsNullOrEmpty(InstallLocation); } }
    }

    public class LargeFileItem : Observable
    {
        private bool _isSelected;
        public bool IsSelected
        {
            get { return _isSelected; }
            set
            {
                if (_isSelected != value)
                {
                    _isSelected = value;
                    Raise("IsSelected");
                }
            }
        }

        public string FullPath { get; set; }
        public string Name { get; set; }
        public string DirectoryPath { get; set; }
        public string Category { get; set; }
        public string CategoryLabel { get; set; }
        public long SizeBytes { get; set; }
        public string ModifiedDate { get; set; }

        public string SizeText { get { return FormatHelper.FormatBytes(SizeBytes); } }
        public string Subtitle { get { return (Owner == null ? "" : "Parte de " + Owner + "  ·  ") + DirectoryPath + "  ·  Modificado: " + ModifiedDate; } }

        // Juego o programa instalado al que pertenece: borrarlo suelto lo rompería.
        public string Owner { get; set; }
        public bool CanRecycle { get { return Owner == null; } }
    }

    public class HeavyFolderItem
    {
        public string FullPath { get; set; }
        public string Name { get; set; }
        public long SizeBytes { get; set; }
        public string SizeText { get { return FormatHelper.FormatBytes(SizeBytes); } }
    }

    public class CleanTarget
    {
        public string Key { get; set; }
        public string Title { get; set; }
        public string Detail { get; set; }
        public string Glyph { get; set; }
        public string ActionLabel { get; set; }
        public List<string> Paths { get; set; }
        public int MinAgeHours { get; set; }
        public long Bytes { get; set; }
        public string SizeText { get { return FormatHelper.FormatBytes(Bytes); } }
    }

    // Opción de una lista del interfaz: sección, chip, interfaz o destino de escaneo.
    public class Option : Observable
    {
        public string Key { get; set; }
        public string Label { get; set; }
        public string Glyph { get; set; }
        public string Detail { get; set; }
        public string Tip { get { return Label + " (" + Badge + ")"; } }

        private string _badge;
        public string Badge { get { return _badge; } set { _badge = value; Raise("Badge"); } }
    }

    public class DuplicateGroup
    {
        public List<LargeFileItem> Files { get; set; }
        public string Title { get { return string.Format("{0} copias de {1}", Files.Count, Files[0].SizeText); } }
        public long WastedBytes { get { return Files[0].SizeBytes * (Files.Count - 1); } }
        public string WastedText { get { return FormatHelper.FormatBytes(WastedBytes) + " recuperables"; } }
    }

    public class StartupItem : Observable
    {
        public string Name { get; set; }
        public string Command { get; set; }
        public string Source { get; set; }
        public bool IsMachine { get; set; }
        public string ApprovedKey { get; set; }
        public string ValueName { get; set; }

        private bool _enabled;
        public bool Enabled { get { return _enabled; } set { _enabled = value; Raise("Enabled"); } }
    }

    public class ScanProgressInfo
    {
        public int FilesScanned { get; set; }
        public int LargeFilesFound { get; set; }
        public long TotalLargeBytes { get; set; }
        public string CurrentPath { get; set; }
    }

    public class ScanResult
    {
        public List<LargeFileItem> Files { get; set; }
        public List<HeavyFolderItem> TopFolders { get; set; }
        public int FilesScanned { get; set; }
        public bool Cancelled { get; set; }
    }

    public static class FormatHelper
    {
        private static readonly string[] Units = { "B", "KB", "MB", "GB", "TB" };

        public static string FormatBytes(long bytes)
        {
            if (bytes <= 0) return "0 B";
            double val = bytes;
            int idx = 0;
            while (val >= 1024 && idx < Units.Length - 1)
            {
                val /= 1024.0;
                idx++;
            }
            if (val >= 100) return string.Format("{0:0} {1}", val, Units[idx]);
            if (val >= 10) return string.Format("{0:0.0} {1}", val, Units[idx]);
            return string.Format("{0:0.00} {1}", val, Units[idx]);
        }
    }
}
