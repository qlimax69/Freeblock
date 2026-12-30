using System;
using System.Collections.Generic;
using System.IO;
using System.Web.Script.Serialization;

namespace Freeblock
{
    public class ManualGame
    {
        public string Name { get; set; }
        public string Exe { get; set; }
    }

    public class AppSettings
    {
        public string Interface { get; set; }
        public string Palette { get; set; }
        public bool CoverView { get; set; }
        public bool CloseToTray { get; set; }
        public List<string> Favorites { get; set; }
        public List<ManualGame> ManualGames { get; set; }
        public Dictionary<string, int> PlayMinutes { get; set; }
        public Dictionary<string, string> LastPlayed { get; set; }

        public AppSettings()
        {
            Interface = "panel";
            Palette = "marea";
            CoverView = true;
            Favorites = new List<string>();
            ManualGames = new List<ManualGame>();
            PlayMinutes = new Dictionary<string, int>();
            LastPlayed = new Dictionary<string, string>();
        }

        public static readonly string Folder = Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.ApplicationData), "Freeblock");
        private static readonly string FilePath = Path.Combine(Folder, "ajustes.json");

        public static AppSettings Load()
        {
            string path = FilePath;
            if (!File.Exists(path)) return new AppSettings();
            try { return new JavaScriptSerializer().Deserialize<AppSettings>(File.ReadAllText(path)) ?? new AppSettings(); }
            catch (Exception)
            {
                // Ilegible: se aparta en vez de sobrescribirlo, por si se quiere recuperar.
                File.Copy(path, path + ".roto", true);
                return new AppSettings();
            }
        }

        public void Save()
        {
            Directory.CreateDirectory(Folder);
            string tmp = FilePath + ".tmp";
            File.WriteAllText(tmp, new JavaScriptSerializer().Serialize(this));
            if (File.Exists(FilePath)) File.Replace(tmp, FilePath, null);
            else File.Move(tmp, FilePath);
        }
    }
}
