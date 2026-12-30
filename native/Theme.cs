using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Reflection;
using System.Windows;
using System.Windows.Markup;
using System.Windows.Media;

namespace EspacioLimpio
{
    public class Palette
    {
        public string Key { get; set; }
        public string Label { get; set; }
        public string Fondo { get; set; }
        public string Panel { get; set; }
        public string Elevado { get; set; }
        public string Borde { get; set; }
        public string Tinta { get; set; }
        public string Tenue { get; set; }
        public string Acento { get; set; }
        public string SobreAcento { get; set; }
        public string Peligro { get; set; }
        public string Juegos { get; set; }
        public string Programas { get; set; }
        public string Archivos { get; set; }
        public string SobreMapa { get; set; }
    }

    public static class Theme
    {
        // Contraste de texto >= 4,5:1 y tonos del mapa distinguibles con daltonismo, comprobados al elegirlos.
        public static readonly List<Palette> Palettes = new List<Palette>
        {
            new Palette { Key = "marea", Label = "Marea", Fondo = "#0E2329", Panel = "#15303A", Elevado = "#1D3F4A", Borde = "#2C5360", Tinta = "#EAF3F0", Tenue = "#9DBAB9",
                Acento = "#FF8A5C", SobreAcento = "#2A0F05", Peligro = "#FF9C9C", Juegos = "#E8703F", Programas = "#16A596", Archivos = "#5F86E6", SobreMapa = "#07161B" },
            new Palette { Key = "berenjena", Label = "Berenjena", Fondo = "#22132B", Panel = "#2E1B3A", Elevado = "#3C254A", Borde = "#553768", Tinta = "#F6ECF5", Tenue = "#C0A5C6",
                Acento = "#F5C04A", SobreAcento = "#2B1B00", Peligro = "#FF9AA0", Juegos = "#CF8A1F", Programas = "#D0589A", Archivos = "#3F8FE0", SobreMapa = "#160A1D" },
            new Palette { Key = "niebla", Label = "Niebla", Fondo = "#E3E8EC", Panel = "#F4F6F8", Elevado = "#FFFFFF", Borde = "#C3CCD4", Tinta = "#14212B", Tenue = "#4C5D6A",
                Acento = "#2340C7", SobreAcento = "#FFFFFF", Peligro = "#B3261E", Juegos = "#2340C7", Programas = "#B4531A", Archivos = "#07855F", SobreMapa = "#FFFFFF" },
            new Palette { Key = "menta", Label = "Menta", Fondo = "#CFE3D8", Panel = "#E4F0E9", Elevado = "#F5FAF7", Borde = "#A6C6B5", Tinta = "#0F2D24", Tenue = "#3F6152",
                Acento = "#B8321C", SobreAcento = "#FFFFFF", Peligro = "#A3180F", Juegos = "#B8321C", Programas = "#2A5FD0", Archivos = "#0A7A52", SobreMapa = "#FFFFFF" },
            new Palette { Key = "contraste", Label = "Alto contraste", Fondo = "#000000", Panel = "#0A0A0A", Elevado = "#1A1A1A", Borde = "#8A8A8A", Tinta = "#FFFFFF", Tenue = "#DDDDDD",
                Acento = "#FFE100", SobreAcento = "#000000", Peligro = "#FF9090", Juegos = "#CC8F00", Programas = "#3F8FE8", Archivos = "#D85FA0", SobreMapa = "#000000" }
        };

        public static Palette Find(string key) { return Palettes.FirstOrDefault(p => p.Key == key) ?? Palettes[0]; }

        public static object LoadXaml(string name)
        {
            using (Stream s = Assembly.GetExecutingAssembly().GetManifestResourceStream(name)) return XamlReader.Load(s);
        }

        public static Color ToColor(string hex) { return (Color)ColorConverter.ConvertFromString(hex); }

        public static void Apply(ResourceDictionary res, Palette p, string ui)
        {
            var brushes = new Dictionary<string, string>
            {
                { "Fondo", p.Fondo }, { "Panel", p.Panel }, { "Elevado", p.Elevado }, { "Borde", p.Borde }, { "Tinta", p.Tinta }, { "Tenue", p.Tenue },
                { "Acento", p.Acento }, { "SobreAcento", p.SobreAcento }, { "Peligro", p.Peligro },
                { "MapaJuegos", p.Juegos }, { "MapaProgramas", p.Programas }, { "MapaArchivos", p.Archivos }, { "SobreMapa", p.SobreMapa }
            };
            foreach (var kv in brushes) res[kv.Key] = Frozen(ToColor(kv.Value));

            Color bg = ToColor(p.Fondo);
            res["FondoColor"] = bg;
            res["FondoColor80"] = Color.FromArgb(204, bg.R, bg.G, bg.B);
            res["FondoColor20"] = Color.FromArgb(50, bg.R, bg.G, bg.B);
            res["FondoColor0"] = Color.FromArgb(0, bg.R, bg.G, bg.B);
            res["FondoVelo"] = Frozen(Color.FromArgb(204, bg.R, bg.G, bg.B));

            res["Radio"] = new CornerRadius(ui == "panel" ? 5 : ui == "mini" ? 9 : ui == "consola" ? 3 : 0);
            res["TamTitulo"] = ui == "consola" ? 38.0 : 27.0;
            res["Ancho"] = ui == "panel" || ui == "mini" ? FontStretches.Normal : FontStretches.Condensed;
        }

        private static SolidColorBrush Frozen(Color c)
        {
            var b = new SolidColorBrush(c);
            b.Freeze();
            return b;
        }
    }
}
