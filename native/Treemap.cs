using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Windows;
using System.Windows.Controls;

namespace EspacioLimpio
{
    // Un bloque del mapa del disco: un juego, un programa, una categoría de archivos, lo no identificado o lo libre.
    public class DiskBlock
    {
        public string Name { get; set; }
        public string Kind { get; set; } // juego | programa | archivos | resto | libre
        public string Detail { get; set; }
        public string Category { get; set; }
        public long Bytes { get; set; }
        public InstalledItem Item { get; set; }
        public string SizeText { get { return FormatHelper.FormatBytes(Bytes); } }
        public string Tip { get { return Name + "\n" + SizeText; } }
        public object Content { get { return (object)Item ?? this; } }
    }

    public static class DiskMap
    {
        public static List<DiskBlock> Build(DriveItem drive, string systemRoot, IEnumerable<InstalledItem> installed, ScanResult scan)
        {
            var blocks = new List<DiskBlock>();
            long minBytes = drive.TotalBytes / 400; // por debajo del 0,25 % el bloque no se puede pulsar
            long small = 0;
            int smallCount = 0;
            foreach (var i in installed.Where(i => i.SizeBytes > 0))
            {
                string root = i.HasLocation ? Path.GetPathRoot(i.InstallLocation) : systemRoot;
                if (!root.Equals(drive.Root, StringComparison.OrdinalIgnoreCase)) continue;
                if (i.SizeBytes < minBytes) { small += i.SizeBytes; smallCount++; continue; }
                blocks.Add(new DiskBlock { Name = i.Name, Kind = i.IsGame ? "juego" : "programa", Bytes = i.SizeBytes, Item = i });
            }
            if (small > 0)
                blocks.Add(new DiskBlock { Name = "Otros " + smallCount + " programas", Kind = "programa", Bytes = small, Detail = "Juegos y programas pequeños, agrupados." });

            if (scan != null)
                foreach (var g in scan.Files.Where(f => f.CanRecycle && f.FullPath.StartsWith(drive.Root, StringComparison.OrdinalIgnoreCase)).GroupBy(f => f.Category))
                    blocks.Add(new DiskBlock { Name = ScannerEngine.CategoryLabels[g.Key], Kind = "archivos", Category = g.Key, Bytes = g.Sum(f => f.SizeBytes), Detail = g.Count() + " archivos del último escaneo." });

            long rest = drive.UsedBytes - blocks.Sum(b => b.Bytes);
            if (rest > 0)
                blocks.Add(new DiskBlock { Name = "Sin identificar", Kind = "resto", Bytes = rest,
                    Detail = "Windows, tus archivos y datos de aplicaciones. Escanea el disco para saber qué archivos pesados hay aquí." });
            blocks.Add(new DiskBlock { Name = "Libre", Kind = "libre", Bytes = drive.FreeBytes, Detail = "Espacio disponible." });
            return blocks.Where(b => b.Bytes > 0).OrderByDescending(b => b.Bytes).ToList();
        }
    }

    // Reparte el área en rectángulos proporcionales al tamaño (algoritmo "squarified").
    public class TreemapPanel : Panel
    {
        private const double Gap = 2;

        public static Rect[] Arrange(IList<double> weights, Rect area)
        {
            var result = new Rect[weights.Count];
            double total = weights.Sum();
            if (total <= 0 || area.Width <= 0 || area.Height <= 0) return result;
            double scale = area.Width * area.Height / total;

            int i = 0;
            while (i < weights.Count)
            {
                double side = Math.Min(area.Width, area.Height);
                double sum = weights[i] * scale;
                double worst = Worst(sum, weights[i] * scale, weights[i] * scale, side);
                int end = i + 1;
                while (end < weights.Count)
                {
                    double next = sum + weights[end] * scale;
                    double ratio = Worst(next, weights[i] * scale, weights[end] * scale, side);
                    if (ratio > worst) break;
                    sum = next;
                    worst = ratio;
                    end++;
                }

                bool vertical = area.Width >= area.Height;
                double thick = side > 0 ? sum / side : 0;
                double pos = vertical ? area.Y : area.X;
                for (int k = i; k < end; k++)
                {
                    double len = thick > 0 ? weights[k] * scale / thick : 0;
                    result[k] = vertical ? new Rect(area.X, pos, thick, len) : new Rect(pos, area.Y, len, thick);
                    pos += len;
                }
                area = vertical
                    ? new Rect(area.X + thick, area.Y, Math.Max(0, area.Width - thick), area.Height)
                    : new Rect(area.X, area.Y + thick, area.Width, Math.Max(0, area.Height - thick));
                i = end;
            }
            return result;
        }

        private static double Worst(double sum, double max, double min, double side)
        {
            double s2 = side * side, sum2 = sum * sum;
            return Math.Max(s2 * max / sum2, sum2 / (s2 * min));
        }

        private Rect[] Rects(Size size)
        {
            var weights = Children.Cast<FrameworkElement>().Select(c => (double)((DiskBlock)c.DataContext).Bytes).ToList();
            return Arrange(weights, new Rect(size));
        }

        protected override Size MeasureOverride(Size available)
        {
            var size = new Size(double.IsInfinity(available.Width) ? 0 : available.Width, double.IsInfinity(available.Height) ? 0 : available.Height);
            var rects = Rects(size);
            for (int i = 0; i < Children.Count; i++)
            {
                double w = Math.Max(0, rects[i].Width - Gap), h = Math.Max(0, rects[i].Height - Gap);
                // La plantilla oculta el texto cuando el bloque no da para leerlo.
                ((FrameworkElement)Children[i]).Tag = w < 64 || h < 40 ? "pequeño" : null;
                Children[i].Measure(new Size(w, h));
            }
            return size;
        }

        protected override Size ArrangeOverride(Size final)
        {
            var rects = Rects(final);
            for (int i = 0; i < Children.Count; i++)
                Children[i].Arrange(new Rect(rects[i].X, rects[i].Y, Math.Max(0, rects[i].Width - Gap), Math.Max(0, rects[i].Height - Gap)));
            return final;
        }
    }
}
