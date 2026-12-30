using System;
using System.Collections.Generic;
using System.ComponentModel;
using System.Diagnostics;
using System.Globalization;
using System.IO;
using System.Linq;
using System.Reflection;
using System.Runtime.InteropServices;
using System.Threading;
using System.Threading.Tasks;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Controls.Primitives;
using System.Windows.Data;
using System.Windows.Input;
using System.Windows.Interop;
using System.Windows.Media;
using System.Windows.Media.Animation;
using System.Windows.Shapes;
using System.Windows.Threading;
using Forms = System.Windows.Forms;

namespace EspacioLimpio
{
    public class MainWindow : Window
    {
        private readonly AppSettings _settings = AppSettings.Load();
        private readonly FrameworkElement _root;
        private readonly Forms.NotifyIcon _tray = new Forms.NotifyIcon();
        private readonly DispatcherTimer _toastTimer = new DispatcherTimer { Interval = TimeSpan.FromSeconds(4) };
        private readonly DispatcherTimer _playTimer = new DispatcherTimer { Interval = TimeSpan.FromMinutes(1) };

        private List<DriveItem> _drives = new List<DriveItem>();
        private List<InstalledItem> _games = new List<InstalledItem>();
        private List<InstalledItem> _programs = new List<InstalledItem>();
        private List<CleanTarget> _clean = new List<CleanTarget>();
        private List<DuplicateGroup> _duplicates = new List<DuplicateGroup>();
        private ScanResult _lastScan;
        private Task _loading;
        private CancellationTokenSource _work;
        private TaskCompletionSource<bool> _dialog;

        private string _view = "inicio";
        private string _gamesPlatform = "all";
        private string _filesCategory = "all";
        private bool _syncing;
        private bool _exiting;
        private Size _normalSize = new Size(1240, 800);

        private readonly List<Option> _sections = new List<Option>
        {
            new Option { Key = "inicio", Label = "Inicio", Glyph = "\uE80F" },
            new Option { Key = "juegos", Label = "Juegos", Glyph = "\uE7FC" },
            new Option { Key = "programas", Label = "Programas", Glyph = "\uE71D" },
            new Option { Key = "limpieza", Label = "Limpieza", Glyph = "\uEA99" },
            new Option { Key = "archivos", Label = "Archivos", Glyph = "\uE8A5" },
            new Option { Key = "carpetas", Label = "Carpetas", Glyph = "\uE8B7" },
            new Option { Key = "duplicados", Label = "Duplicados", Glyph = "\uE8C8" },
            new Option { Key = "arranque", Label = "Arranque", Glyph = "\uE7E8" },
            new Option { Key = "ajustes", Label = "Ajustes", Glyph = "\uE713" }
        };

        private readonly List<Option> _interfaces = new List<Option>
        {
            new Option { Key = "panel", Label = "Panel", Glyph = "\uE8FD", Badge = "Ctrl+1", Detail = "Barra lateral y listas. Para ordenar el PC." },
            new Option { Key = "consola", Label = "Consola", Glyph = "\uE7F4", Badge = "Ctrl+2", Detail = "Tus juegos a pantalla completa. Se maneja con las flechas e Intro." },
            new Option { Key = "mapa", Label = "Mapa", Glyph = "\uE80A", Badge = "Ctrl+3", Detail = "El disco dibujado a escala: cada bloque ocupa lo que pesa." },
            new Option { Key = "mini", Label = "Mini", Glyph = "\uE73F", Badge = "Ctrl+4", Detail = "Una ventana pequeña para buscar y abrir." }
        };

        public MainWindow()
        {
            Title = "EspacioLimpio";
            WindowStartupLocation = WindowStartupLocation.CenterScreen;
            FontFamily = new FontFamily("Segoe UI Variable Text, Segoe UI");
            FontSize = 14;
            UseLayoutRounding = true;
            SetResourceReference(BackgroundProperty, "Fondo");

            _root = (FrameworkElement)Theme.LoadXaml("Ventana.xaml");
            Content = _root;
            BindLists();
            WireEvents();
            SetupTray();

            var helper = new WindowInteropHelper(this);
            helper.EnsureHandle();
            HwndSource.FromHwnd(helper.Handle).AddHook(OnWindowMessage);
            bool hotkey = RegisterHotKey(helper.Handle, 1, MOD_ALT | MOD_CONTROL | MOD_NOREPEAT, (uint)KeyInterop.VirtualKeyFromKey(Key.J));
            Q<TextBlock>("AjAtajo").Text = hotkey
                ? "Ctrl+Alt+J muestra u oculta la ventana desde cualquier programa."
                : "Otro programa ya usa Ctrl+Alt+J, así que ese atajo para mostrar la ventana no funciona ahora.";

            SetInterface(_settings.Interface);
            _loading = LoadDataAsync();
        }

        private T Q<T>(string name) where T : class { return (T)_root.FindName(name); }

        private static Visibility Show(bool visible) { return visible ? Visibility.Visible : Visibility.Collapsed; }

        private void BindLists()
        {
            foreach (string n in new[] { "NavPanel", "NavConsola", "NavMapa" }) Q<ListBox>(n).ItemsSource = _sections;
            foreach (string n in new[] { "SelPanel", "SelConsola", "SelMapa", "SelMini", "SelAjustes" }) Q<ListBox>(n).ItemsSource = _interfaces;
            Q<ListBox>("SelPaleta").ItemsSource = Theme.Palettes;
            Q<TextBlock>("ResumenJuegos").Text = "Buscando juegos…";
            Q<TextBlock>("ResumenProgramas").Text = "Buscando programas…";
            Q<TextBlock>("TituloInicio").Text = "Midiendo tus discos…";
        }

        private void WireEvents()
        {
            // Los botones llevan la acción en Tag y el elemento en DataContext.
            AddHandler(ButtonBase.ClickEvent, new RoutedEventHandler(OnAction));
            AddHandler(Selector.SelectionChangedEvent, new SelectionChangedEventHandler(OnSelection));
            PreviewKeyDown += OnKey;
            MouseDoubleClick += OnDoubleClick;
            Closing += OnClosing;

            Q<TextBox>("BuscarJuegos").TextChanged += (s, e) => RenderGames();
            Q<ComboBox>("OrdenJuegos").SelectionChanged += (s, e) => RenderGames();
            Q<TextBox>("BuscarProgramas").TextChanged += (s, e) => RenderPrograms();
            Q<ComboBox>("OrdenProgramas").SelectionChanged += (s, e) => RenderPrograms();
            Q<TextBox>("BuscarArchivos").TextChanged += (s, e) => RenderFiles();
            Q<ComboBox>("OrdenArchivos").SelectionChanged += (s, e) => RenderFiles();
            Q<TextBox>("BuscarMini").TextChanged += (s, e) => RenderMini();

            _toastTimer.Tick += (s, e) => { _toastTimer.Stop(); Q<Border>("Aviso").Visibility = Visibility.Collapsed; };
            _playTimer.Tick += async (s, e) => await TrackRunningGamesAsync();
            _playTimer.Start();
        }

        // ---------- Acciones ----------

        private async void OnAction(object sender, RoutedEventArgs e)
        {
            var el = e.OriginalSource as FrameworkElement;
            var action = el == null ? null : el.Tag as string;
            if (action == null) return;
            var item = el.DataContext as InstalledItem;
            try
            {
                switch (action)
                {
                    case "lanzar": Launch(item); break;
                    case "favorito": ToggleFavorite(item); break;
                    case "carpeta": ScannerEngine.RevealInExplorer(item.InstallLocation); break;
                    case "desinstalar": await UninstallAsync(item); break;
                    case "refrescar": await ReloadAsync(); break;
                    case "anadirJuego": await AddGameAsync(); break;
                    case "vistaJuegos": _settings.CoverView = !_settings.CoverView; _settings.Save(); RenderGames(); break;
                    case "olvidados": Q<ComboBox>("OrdenJuegos").SelectedIndex = 1; SwitchView("juegos"); break;
                    case "limpiar": await CleanAsync((CleanTarget)el.DataContext); break;
                    case "irArchivos": SwitchView("archivos"); break;
                    case "escanear": await ScanAsync(); break;
                    case "detener": if (_work != null) _work.Cancel(); break;
                    case "mostrar":
                        var file = el.DataContext as LargeFileItem;
                        ScannerEngine.RevealInExplorer(file != null ? file.FullPath : ((HeavyFolderItem)el.DataContext).FullPath);
                        break;
                    case "seleccion": UpdateSelectionBars(); break;
                    case "desmarcar": foreach (var f in CurrentFiles()) f.IsSelected = false; UpdateSelectionBars(); break;
                    case "papelera": await RecycleSelectedAsync(); break;
                    case "duplicados": await FindDuplicatesAsync(); break;
                    case "marcarCopias":
                        foreach (var g in _duplicates) for (int i = 0; i < g.Files.Count; i++) g.Files[i].IsSelected = i > 0;
                        UpdateSelectionBars();
                        break;
                    case "arranque": ToggleStartup((StartupItem)el.DataContext); break;
                    case "bloque": OpenBlock((DiskBlock)el.DataContext); break;
                    case "ajArranque": SystemTools.SetStartsWithWindows(Assembly.GetExecutingAssembly().Location, ((CheckBox)el).IsChecked == true); break;
                    case "ajBandeja": _settings.CloseToTray = ((CheckBox)el).IsChecked == true; _settings.Save(); break;
                    case "dialogoSi": CloseDialog(true); break;
                    case "dialogoNo": CloseDialog(false); break;
                }
            }
            catch (Win32Exception ex)
            {
                if (ex.NativeErrorCode != 1223) Toast("Windows no pudo hacerlo: " + ex.Message); // 1223: el usuario canceló el permiso
            }
            catch (Exception ex) { Toast("No se pudo completar: " + ex.Message); }
        }

        private void OnSelection(object sender, SelectionChangedEventArgs e)
        {
            var list = e.OriginalSource as ListBox;
            if (list == null || _syncing || list.SelectedItem == null) return;
            var option = list.SelectedItem as Option;
            switch (list.Tag as string)
            {
                case "nav": SwitchView(option.Key); break;
                case "interfaz": SetInterface(option.Key); break;
                case "paleta":
                    _settings.Palette = ((Palette)list.SelectedItem).Key;
                    _settings.Save();
                    ApplyTheme();
                    break;
                case "filtroJuegos": _gamesPlatform = option.Key; RenderGames(); break;
                case "filtroArchivos": _filesCategory = option.Key; RenderFiles(); break;
                case "discoMapa": RenderMap(); break;
                case "estante": ShowHero((InstalledItem)list.SelectedItem); break;
            }
        }

        private void OnKey(object sender, KeyEventArgs e)
        {
            if (_dialog != null)
            {
                if (e.Key == Key.Escape) { CloseDialog(false); e.Handled = true; }
                return;
            }
            if (Keyboard.Modifiers == ModifierKeys.Control && e.Key >= Key.D1 && e.Key <= Key.D4)
            {
                SetInterface(_interfaces[e.Key - Key.D1].Key);
                e.Handled = true;
            }
            else if (Keyboard.Modifiers == ModifierKeys.Control && e.Key == Key.F)
            {
                string box = _settings.Interface == "mini" ? "BuscarMini" : _view == "programas" ? "BuscarProgramas" : _view == "archivos" ? "BuscarArchivos" : "BuscarJuegos";
                if (box == "BuscarJuegos") SwitchView("juegos");
                Q<TextBox>(box).Focus();
                e.Handled = true;
            }
            else if (e.Key == Key.F5) { var ignored = ReloadAsync(); e.Handled = true; }
            else if (_settings.Interface == "mini") OnMiniKey(e);
            else if (e.Key == Key.Enter && Keyboard.FocusedElement is ListBoxItem)
            {
                var item = ((ListBoxItem)Keyboard.FocusedElement).DataContext as InstalledItem;
                if (item != null) { Launch(item); e.Handled = true; }
            }
        }

        private void OnMiniKey(KeyEventArgs e)
        {
            var list = Q<ListBox>("ListaMini");
            if (e.Key == Key.Escape) WindowState = WindowState.Minimized;
            else if (e.Key == Key.Enter && !(Keyboard.FocusedElement is Button) && list.SelectedItem != null) Launch((InstalledItem)list.SelectedItem);
            else if ((e.Key == Key.Down || e.Key == Key.Up) && Q<TextBox>("BuscarMini").IsKeyboardFocused && list.Items.Count > 0)
            {
                list.SelectedIndex = Math.Max(0, Math.Min(list.Items.Count - 1, list.SelectedIndex + (e.Key == Key.Down ? 1 : -1)));
                list.ScrollIntoView(list.SelectedItem);
            }
            else return;
            e.Handled = true;
        }

        private void OnDoubleClick(object sender, MouseButtonEventArgs e)
        {
            // Solo en las listas de lanzamiento, y no si el doble clic cae en un botón.
            var node = e.OriginalSource as DependencyObject;
            while (node != null && !(node is ListBoxItem) && !(node is ButtonBase))
                node = node is Visual ? VisualTreeHelper.GetParent(node) : LogicalTreeHelper.GetParent(node);
            var row = node as ListBoxItem;
            if (row == null) return;
            string tag = ItemsControl.ItemsControlFromItemContainer(row).Tag as string;
            if (tag == "estante" || tag == "caratulas" || tag == "mini") Launch((InstalledItem)row.DataContext);
        }

        // ---------- Interfaz y navegación ----------

        private void SetInterface(string key)
        {
            if (_interfaces.All(i => i.Key != key)) key = "panel";
            bool wasMini = MinWidth == 360;
            if (key == "mini" && !wasMini)
            {
                if (WindowState == WindowState.Maximized) WindowState = WindowState.Normal;
                if (IsLoaded) _normalSize = new Size(ActualWidth, ActualHeight);
                MinWidth = 360; MinHeight = 420; Width = 440; Height = 620;
            }
            else if (key != "mini" && (wasMini || !IsLoaded))
            {
                Width = _normalSize.Width; Height = _normalSize.Height; MinWidth = 1000; MinHeight = 700;
            }

            if (_settings.Interface != key) { _settings.Interface = key; _settings.Save(); }
            Q<DockPanel>("Cuerpo").Visibility = Show(key != "mini");
            Q<DockPanel>("Mini").Visibility = Show(key == "mini");
            Q<Border>("ChromePanel").Visibility = Show(key == "panel");
            Q<DockPanel>("ChromeConsola").Visibility = Show(key == "consola");
            Q<Border>("ChromeMapa").Visibility = Show(key == "mapa");
            Q<Grid>("Paginas").Margin = key == "consola" ? new Thickness(36, 20, 28, 18) : key == "mapa" ? new Thickness(18, 14, 18, 12) : new Thickness(30, 24, 26, 20);

            ApplyTheme();
            Sync(() =>
            {
                foreach (string n in new[] { "SelPanel", "SelConsola", "SelMapa", "SelMini", "SelAjustes" })
                    Q<ListBox>(n).SelectedItem = _interfaces.First(i => i.Key == key);
            });
            SwitchView(_view);
            if (key == "mini") { RenderMini(); Dispatcher.BeginInvoke(DispatcherPriority.Input, new Action(() => Q<TextBox>("BuscarMini").Focus())); }
        }

        private void ApplyTheme()
        {
            var palette = Theme.Find(_settings.Palette);
            Theme.Apply(Application.Current.Resources, palette, _settings.Interface);
            Sync(() => Q<ListBox>("SelPaleta").SelectedItem = palette);

            // Colorea la barra de título nativa (Windows 11; en Windows 10 la llamada no tiene efecto).
            IntPtr hwnd = new WindowInteropHelper(this).Handle;
            SetCaption(hwnd, 35, palette.Fondo);
            SetCaption(hwnd, 36, palette.Tinta);
        }

        private void Sync(Action change)
        {
            bool before = _syncing;
            _syncing = true;
            try { change(); }
            finally { _syncing = before; }
        }

        private void SwitchView(string view)
        {
            _view = view;
            string ui = _settings.Interface;
            string page = view == "inicio" ? "PagInicio" + (ui == "consola" ? "Consola" : ui == "mapa" ? "Mapa" : "Panel")
                                           : "Pag" + char.ToUpperInvariant(view[0]) + view.Substring(1);
            foreach (FrameworkElement p in Q<Grid>("Paginas").Children)
            {
                bool show = p.Name == page;
                if (show && p.Visibility != Visibility.Visible) Enter(p);
                p.Visibility = Show(show);
            }
            Q<Grid>("FondoConsola").Visibility = Show(ui == "consola" && view == "inicio");
            Sync(() =>
            {
                foreach (string n in new[] { "NavPanel", "NavConsola", "NavMapa" })
                    Q<ListBox>(n).SelectedItem = _sections.First(s => s.Key == view);
            });

            if (view == "arranque") Q<ListBox>("ListaArranque").ItemsSource = SystemTools.GetStartupItems();
            if (view == "ajustes")
            {
                Q<CheckBox>("AjArranque").IsChecked = SystemTools.StartsWithWindows;
                Q<CheckBox>("AjBandeja").IsChecked = _settings.CloseToTray;
            }
            if (page == "PagInicioConsola") FocusShelf();
        }

        private static void Enter(FrameworkElement page)
        {
            if (!SystemParameters.ClientAreaAnimation) return;
            var ease = new CubicEase { EasingMode = EasingMode.EaseOut };
            var move = new TranslateTransform();
            page.RenderTransform = move;
            page.BeginAnimation(OpacityProperty, new DoubleAnimation(0, 1, TimeSpan.FromMilliseconds(180)));
            move.BeginAnimation(TranslateTransform.YProperty, new DoubleAnimation(10, 0, TimeSpan.FromMilliseconds(220)) { EasingFunction = ease });
        }

        // ---------- Datos ----------

        private Task ReloadAsync()
        {
            if (_loading == null || _loading.IsCompleted) _loading = LoadDataAsync();
            return _loading;
        }

        private async Task LoadDataAsync()
        {
            try
            {
                _drives = await Task.Run(() => ScannerEngine.GetDrives());
                RenderDrives();
                FillScanTargets();

                var cleanTask = Task.Run(() => SystemTools.GetCleanTargets());
                var software = await Task.Run(() => ScannerEngine.GetInstalledSoftware(_drives));
                _games = software.Item1.Concat(_settings.ManualGames.Select(ToItem)).ToList();
                _programs = software.Item2;
                foreach (var i in _games.Concat(_programs)) ApplySavedState(i);

                Section("juegos").Badge = _games.Count.ToString();
                Section("programas").Badge = _programs.Count.ToString();
                Q<TextBlock>("ResumenJuegos").Text = string.Format("{0} instalados, {1} en total", _games.Count, FormatHelper.FormatBytes(_games.Sum(g => g.SizeBytes)));
                Q<TextBlock>("ResumenProgramas").Text = string.Format("{0} instalados, {1} según sus instaladores", _programs.Count, FormatHelper.FormatBytes(_programs.Sum(p => p.SizeBytes)));
                RenderPlatforms();
                RenderGames();
                RenderPrograms();
                RenderHome();
                RenderDrives();
                RenderMini();
                var running = TrackRunningGamesAsync(false);

                _clean = await cleanTask;
                RenderClean();
            }
            catch (Exception ex) { Toast("No se pudieron leer los datos del PC: " + ex.Message); }
        }

        private Option Section(string key) { return _sections.First(s => s.Key == key); }

        private static InstalledItem ToItem(ManualGame g)
        {
            string dir = System.IO.Path.GetDirectoryName(g.Exe);
            return new InstalledItem
            {
                Name = g.Name, Platform = "Añadido a mano", IsGame = true, IsManual = true, LaunchTarget = g.Exe, IconPath = g.Exe,
                InstallLocation = Directory.Exists(dir) ? dir : ""
            };
        }

        private void ApplySavedState(InstalledItem i)
        {
            i.IsFavorite = _settings.Favorites.Contains(i.Id);
            if (i.SteamAppId != null) return; // Steam lleva su propia cuenta
            int minutes;
            string last;
            DateTime when;
            if (_settings.PlayMinutes.TryGetValue(i.Id, out minutes)) i.PlayMinutes = minutes;
            if (_settings.LastPlayed.TryGetValue(i.Id, out last) && DateTime.TryParse(last, CultureInfo.InvariantCulture, DateTimeStyles.None, out when)) i.LastPlayed = when;
        }

        private async Task TrackRunningGamesAsync(bool count = true)
        {
            var paths = await Task.Run(() => Launcher.RunningExePaths());
            bool changed = false;
            foreach (var g in _games)
            {
                g.IsRunning = Launcher.IsRunning(g, paths);
                if (!g.IsRunning || !count || g.SteamAppId != null) continue;
                g.PlayMinutes++;
                _settings.PlayMinutes[g.Id] = g.PlayMinutes;
                MarkPlayed(g);
                changed = true;
            }
            if (changed) TrySave();
        }

        private void MarkPlayed(InstalledItem g)
        {
            g.LastPlayed = DateTime.Now;
            g.Refresh();
            if (g.SteamAppId == null) _settings.LastPlayed[g.Id] = DateTime.Now.ToString("s", CultureInfo.InvariantCulture);
        }

        private void TrySave()
        {
            try { _settings.Save(); }
            catch (Exception ex) { Toast("No se pudieron guardar los ajustes: " + ex.Message); }
        }

        // ---------- Juegos y programas ----------

        private void Launch(InstalledItem item)
        {
            if (!item.CanLaunch) { Toast("No sé cómo iniciar " + item.Name + ". Puedes añadir su .exe desde Juegos, con Añadir juego."); return; }
            try { Launcher.Launch(item); }
            catch (Win32Exception ex)
            {
                if (ex.NativeErrorCode != 1223) Toast("No se pudo iniciar " + item.Name + ": " + ex.Message);
                return;
            }
            Toast("Iniciando " + item.Name + "…");
            if (item.IsGame) { MarkPlayed(item); TrySave(); }
            if (_settings.Interface == "mini") WindowState = WindowState.Minimized;
        }

        private void ToggleFavorite(InstalledItem item)
        {
            item.IsFavorite = !item.IsFavorite;
            _settings.Favorites.Remove(item.Id);
            if (item.IsFavorite) _settings.Favorites.Add(item.Id);
            _settings.Save();
            RenderHome();
        }

        private async Task UninstallAsync(InstalledItem item)
        {
            if (item.IsManual)
            {
                if (!await ConfirmAsync("¿Quitar " + item.Name + " de la lista?", "Lo añadiste a mano, así que solo se quita de aquí. El juego sigue en tu PC.", "Quitar")) return;
                _settings.ManualGames.RemoveAll(g => g.Exe.Equals(item.LaunchTarget, StringComparison.OrdinalIgnoreCase));
                _settings.Save();
                await ReloadAsync();
                return;
            }
            if (!await ConfirmAsync("¿Desinstalar " + item.Name + "?", "Se abrirá su desinstalador. Libera " + item.SizeText + ".", "Abrir desinstalador")) return;
            ScannerEngine.LaunchUninstaller(item);
        }

        private async Task AddGameAsync()
        {
            var dlg = new Microsoft.Win32.OpenFileDialog { Title = "Elige el programa que inicia el juego", Filter = "Programas (*.exe)|*.exe" };
            if (dlg.ShowDialog(this) != true) return;
            if (_games.Any(g => dlg.FileName.Equals(g.LaunchTarget, StringComparison.OrdinalIgnoreCase))) { Toast("Ese juego ya está en la lista."); return; }
            string name = FileVersionInfo.GetVersionInfo(dlg.FileName).FileDescription;
            if (string.IsNullOrWhiteSpace(name)) name = System.IO.Path.GetFileNameWithoutExtension(dlg.FileName);
            _settings.ManualGames.Add(new ManualGame { Name = name.Trim(), Exe = dlg.FileName });
            _settings.Save();
            await ReloadAsync();
            Toast(name.Trim() + " añadido.");
        }

        private static bool Matches(string text, string query)
        {
            return CultureInfo.CurrentCulture.CompareInfo.IndexOf(text ?? "", query, CompareOptions.IgnoreCase | CompareOptions.IgnoreNonSpace) >= 0;
        }

        private void RenderPlatforms()
        {
            var chips = new List<Option> { new Option { Key = "all", Label = "Todos " + _games.Count } };
            chips.AddRange(_games.GroupBy(g => g.Platform).OrderByDescending(g => g.Count()).Select(g => new Option { Key = g.Key, Label = g.Key + " " + g.Count() }));
            if (chips.All(c => c.Key != _gamesPlatform)) _gamesPlatform = "all";
            FillChips("ChipsJuegos", chips, _gamesPlatform);
        }

        private void FillChips(string list, List<Option> chips, string selected)
        {
            Sync(() =>
            {
                Q<ListBox>(list).ItemsSource = chips;
                Q<ListBox>(list).SelectedItem = chips.FirstOrDefault(c => c.Key == selected);
            });
        }

        private static IEnumerable<InstalledItem> ByRecent(IEnumerable<InstalledItem> games)
        {
            return games.OrderByDescending(g => g.IsFavorite).ThenByDescending(g => g.LastPlayed ?? DateTime.MinValue).ThenBy(g => g.Name);
        }

        private void RenderGames()
        {
            string q = Q<TextBox>("BuscarJuegos").Text.Trim();
            var list = _games.Where(g => (_gamesPlatform == "all" || g.Platform == _gamesPlatform) && (q == "" || Matches(g.Name, q) || Matches(g.Platform, q)));
            switch (Q<ComboBox>("OrdenJuegos").SelectedIndex)
            {
                case 1: list = list.OrderBy(g => g.LastPlayed ?? DateTime.MinValue).ThenByDescending(g => g.SizeBytes); break;
                case 2: list = list.OrderByDescending(g => g.PlayMinutes); break;
                case 3: list = list.OrderByDescending(g => g.SizeBytes); break;
                case 4: list = list.OrderBy(g => g.Name); break;
                default: list = ByRecent(list); break;
            }
            var result = list.ToList();
            bool covers = _settings.CoverView;
            Q<Button>("VistaJuegos").Content = covers ? "Ver en lista" : "Ver carátulas";
            Q<ListBox>("ListaCaratulas").Visibility = Show(covers);
            Q<Border>("FichaJuego").Visibility = Show(covers);
            Q<ListBox>("ListaJuegos").Visibility = Show(!covers);
            Q<ListBox>("ListaJuegos").ItemsSource = covers ? null : result;
            SetItems("ListaCaratulas", covers ? result : null);
            Q<TextBlock>("VacioJuegos").Visibility = Show(result.Count == 0 && _games.Count > 0);
        }

        // Cambia los elementos conservando el que estaba elegido.
        private void SetItems(string name, List<InstalledItem> items)
        {
            var list = Q<ListBox>(name);
            var old = list.SelectedItem as InstalledItem;
            list.ItemsSource = items;
            if (items != null) list.SelectedItem = items.FirstOrDefault(i => old != null && i.Id == old.Id) ?? items.FirstOrDefault();
        }

        private void RenderPrograms()
        {
            string q = Q<TextBox>("BuscarProgramas").Text.Trim();
            var list = _programs.Where(p => q == "" || Matches(p.Name, q) || Matches(p.Publisher, q));
            int sort = Q<ComboBox>("OrdenProgramas").SelectedIndex;
            var result = (sort == 1 ? list.OrderByDescending(p => p.InstallDate ?? "") : sort == 2 ? list.OrderBy(p => p.Name) : list.OrderByDescending(p => p.SizeBytes)).ToList();
            Q<ListBox>("ListaProgramas").ItemsSource = result;
            Q<TextBlock>("VacioProgramas").Visibility = Show(result.Count == 0 && _programs.Count > 0);
        }

        private void RenderMini()
        {
            string q = Q<TextBox>("BuscarMini").Text.Trim();
            var all = ByRecent(_games).Concat(_programs.OrderByDescending(p => p.IsFavorite).ThenBy(p => p.Name)).Where(i => i.CanLaunch);
            if (q != "")
                all = all.Where(i => Matches(i.Name, q)).OrderByDescending(i => i.Name.StartsWith(q, StringComparison.CurrentCultureIgnoreCase));
            var result = all.ToList();
            var list = Q<ListBox>("ListaMini");
            list.ItemsSource = result;
            list.SelectedIndex = result.Count > 0 ? 0 : -1;
            Q<TextBlock>("VacioMini").Visibility = Show(q != "" && result.Count == 0);
        }

        // ---------- Inicio ----------

        private void RenderHome()
        {
            var recent = ByRecent(_games.Where(g => g.CanLaunch)).ToList();
            Q<ItemsControl>("Recientes").ItemsSource = recent.Take(5).ToList();
            Q<TextBlock>("SinJuegos").Visibility = Show(recent.Count == 0);

            DateTime limit = DateTime.Today.AddDays(-90);
            var forgotten = _games.Where(g => g.SizeBytes > 0 && (g.LastPlayed == null ? g.SteamAppId != null : g.LastPlayed < limit)).ToList();
            Q<DockPanel>("Olvidados").Visibility = Show(forgotten.Count > 0);
            Q<TextBlock>("OlvidadosTexto").Text = string.Format("{0} que no abres desde hace tres meses o más ocupan {1}.",
                forgotten.Count, FormatHelper.FormatBytes(forgotten.Sum(g => g.SizeBytes)));

            Q<StackPanel>("FichaConsola").Visibility = Show(recent.Count > 0);
            SetItems("Estante", recent);
            if (_settings.Interface == "consola" && _view == "inicio" && IsActive) FocusShelf();
        }

        private void FocusShelf()
        {
            Dispatcher.BeginInvoke(DispatcherPriority.Input, new Action(() =>
            {
                var shelf = Q<ListBox>("Estante");
                if (shelf.SelectedItem == null || !shelf.IsVisible) return;
                shelf.ScrollIntoView(shelf.SelectedItem);
                shelf.UpdateLayout();
                var row = shelf.ItemContainerGenerator.ContainerFromItem(shelf.SelectedItem) as ListBoxItem;
                if (row != null) row.Focus();
            }));
        }

        private async void ShowHero(InstalledItem game)
        {
            var card = Q<StackPanel>("FichaConsola");
            card.DataContext = game;
            var image = await Task.Run(() => game.Hero);
            if (card.DataContext != game) return;
            var hero = Q<Image>("Hero");
            hero.Source = image;
            if (SystemParameters.ClientAreaAnimation) hero.BeginAnimation(OpacityProperty, new DoubleAnimation(0.25, 1, TimeSpan.FromMilliseconds(260)));
        }

        private string SystemRoot { get { return System.IO.Path.GetPathRoot(Environment.SystemDirectory); } }

        private List<DiskBlock> Blocks(DriveItem drive) { return DiskMap.Build(drive, SystemRoot, _games.Concat(_programs), _lastScan); }

        private void RenderDrives()
        {
            string free = FormatHelper.FormatBytes(_drives.Sum(d => d.FreeBytes));
            Q<TextBlock>("TituloInicio").Text = free + " libres en este PC";
            Q<TextBlock>("LibreMini").Text = free + " libres";

            var bars = Q<StackPanel>("BarrasDiscos");
            var strip = Q<StackPanel>("DiscosConsola");
            bars.Children.Clear();
            strip.Children.Clear();
            foreach (var d in _drives)
            {
                var head = new DockPanel { Margin = new Thickness(0, 0, 0, 6) };
                var figure = Text(string.Format("{0} de {1} usados{2}", d.UsedText, d.TotalText, d.UsedPercent >= 90 ? "  ·  Casi lleno" : ""), "Cifra");
                if (d.UsedPercent >= 90) figure.SetResourceReference(TextBlock.ForegroundProperty, "Peligro");
                DockPanel.SetDock(figure, Dock.Right);
                head.Children.Add(figure);
                head.Children.Add(Text(d.DisplayTitle, "Subtitulo"));
                ((TextBlock)head.Children[1]).Margin = new Thickness(0);
                bars.Children.Add(head);

                var groups = Blocks(d).GroupBy(b => b.Kind).ToDictionary(g => g.Key, g => g.Sum(b => b.Bytes));
                var bar = new Grid { Height = 30, Margin = new Thickness(0, 0, 0, 8) };
                var legend = new WrapPanel { Margin = new Thickness(0, 0, 0, 20) };
                foreach (var kind in new[]
                {
                    new { Key = "juego", Label = "Juegos", Brush = "MapaJuegos" }, new { Key = "programa", Label = "Programas", Brush = "MapaProgramas" },
                    new { Key = "archivos", Label = "Archivos escaneados", Brush = "MapaArchivos" }, new { Key = "resto", Label = "Sin identificar", Brush = "Tenue" },
                    new { Key = "libre", Label = "Libre", Brush = "Elevado" }
                })
                {
                    long bytes;
                    if (!groups.TryGetValue(kind.Key, out bytes)) continue;
                    string label = kind.Label + "  " + FormatHelper.FormatBytes(bytes);
                    var seg = Swatch(kind.Brush);
                    seg.Margin = new Thickness(0, 0, 2, 0);
                    seg.ToolTip = label;
                    Grid.SetColumn(seg, bar.ColumnDefinitions.Count);
                    bar.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(bytes, GridUnitType.Star), MinWidth = 4 });
                    bar.Children.Add(seg);

                    var dot = Swatch(kind.Brush);
                    dot.Width = dot.Height = 12;
                    dot.Margin = new Thickness(0, 0, 7, 0);
                    var entry = new StackPanel { Orientation = Orientation.Horizontal, Margin = new Thickness(0, 0, 22, 4) };
                    entry.Children.Add(dot);
                    entry.Children.Add(Text(label, "TextoTenue"));
                    legend.Children.Add(entry);
                }
                bars.Children.Add(bar);
                bars.Children.Add(legend);

                var gauge = new ProgressBar { Maximum = 100, Value = d.UsedPercent, Width = 150, Margin = new Thickness(10, 0, 10, 0), VerticalAlignment = VerticalAlignment.Center };
                strip.Children.Add(Text(d.Letter, "Cifra"));
                strip.Children.Add(gauge);
                var left = Text(d.FreeText + " libres", "TextoTenue");
                left.Margin = new Thickness(0, 0, 28, 0);
                strip.Children.Add(left);
            }

            var chosen = Q<ListBox>("DiscosMapa").SelectedItem as Option;
            FillChips("DiscosMapa", _drives.Select(d => new Option { Key = d.Root, Label = d.DisplayTitle }).ToList(), chosen != null ? chosen.Key : SystemRoot);
            RenderMap();
        }

        private TextBlock Text(string text, string style)
        {
            var t = new TextBlock { Text = text, Style = (Style)FindResource(style), VerticalAlignment = VerticalAlignment.Center };
            return t;
        }

        private static Rectangle Swatch(string brush)
        {
            var r = new Rectangle();
            r.SetResourceReference(Shape.FillProperty, brush);
            return r;
        }

        private void RenderMap()
        {
            var option = Q<ListBox>("DiscosMapa").SelectedItem as Option;
            var drive = option == null ? null : _drives.FirstOrDefault(d => d.Root == option.Key);
            var map = Q<ListBox>("Mapa");
            var old = map.SelectedItem as DiskBlock;
            var blocks = drive == null ? new List<DiskBlock>() : Blocks(drive);
            map.ItemsSource = blocks;
            if (_games.Count + _programs.Count == 0) return; // aún cargando: no elegir nada todavía
            map.SelectedItem = blocks.FirstOrDefault(b => old != null && b.Name == old.Name) ?? blocks.FirstOrDefault(b => b.Item != null) ?? blocks.FirstOrDefault();
        }

        private void OpenBlock(DiskBlock block)
        {
            if (block.Kind == "programa") { SwitchView("programas"); return; }
            SwitchView("archivos");
            if (block.Kind == "archivos")
            {
                _filesCategory = block.Category;
                RenderFileChips();
                RenderFiles();
                return;
            }
            var where = Q<ComboBox>("DondeEscanear");
            string root = ((Option)Q<ListBox>("DiscosMapa").SelectedItem).Key;
            where.SelectedItem = where.Items.Cast<Option>().First(o => o.Key == root);
            var ignored = ScanAsync();
        }

        // ---------- Limpieza ----------

        private void RenderClean()
        {
            Q<ItemsControl>("ListaLimpieza").ItemsSource = _clean;
            Q<ItemsControl>("LimpiezaInicio").ItemsSource = _clean.Where(c => c.Bytes > 0).OrderByDescending(c => c.Bytes).Take(3).ToList();
        }

        private async Task CleanAsync(CleanTarget target)
        {
            if (target.Bytes == 0) { Toast("No hay nada que limpiar ahí."); return; }
            bool bin = target.Key == "bin";
            if (!await ConfirmAsync(bin ? "¿Vaciar la Papelera?" : "¿Limpiar " + target.Title.ToLower() + "?", target.Detail, bin ? "Vaciar" : "Limpiar")) return;

            if (bin)
            {
                bool ok = await Task.Run(() => ScannerEngine.EmptyRecycleBin());
                Toast(ok ? "Papelera vacía: " + target.SizeText + " liberados." : "Windows no pudo vaciar la Papelera.");
            }
            else
            {
                DateTime limit = DateTime.UtcNow.AddHours(-target.MinAgeHours);
                long freed = await Task.Run(() => target.Paths.Sum(p => SystemTools.CleanFolder(p, limit, false)));
                Toast(FormatHelper.FormatBytes(freed) + " liberados." + (freed < target.Bytes ? " El resto está en uso." : ""));
            }
            await ReloadAsync();
        }

        // ---------- Escaneo ----------

        private void FillScanTargets()
        {
            var box = Q<ComboBox>("DondeEscanear");
            var old = box.SelectedItem as Option;
            var options = new List<Option> { new Option { Key = "", Label = "Tus carpetas: Descargas, Escritorio, Documentos, Vídeos, Imágenes y Música" } };
            options.AddRange(_drives.Select(d => new Option { Key = d.Root, Label = "Todo el disco " + d.DisplayTitle }));
            box.ItemsSource = options;
            box.SelectedItem = options.FirstOrDefault(o => old != null && o.Key == old.Key) ?? options[0];
        }

        // Muestra el progreso y garantiza que solo haya un trabajo largo a la vez.
        private async Task<bool> RunAsync(string title, Func<CancellationToken, Task> job)
        {
            if (_work != null) { Toast("Espera a que termine el trabajo en curso o detenlo."); return false; }
            _work = new CancellationTokenSource();
            Q<TextBlock>("ProgresoTexto").Text = title;
            Q<TextBlock>("ProgresoRuta").Text = "";
            Q<ProgressBar>("ProgresoBarra").IsIndeterminate = true;
            Q<Border>("Progreso").Visibility = Visibility.Visible;
            Q<Button>("BtnEscanear").IsEnabled = Q<Button>("BtnDuplicados").IsEnabled = false;
            try
            {
                await job(_work.Token);
                return !_work.IsCancellationRequested;
            }
            catch (OperationCanceledException) { return false; }
            finally
            {
                _work.Dispose();
                _work = null;
                Q<ProgressBar>("ProgresoBarra").IsIndeterminate = false;
                Q<Border>("Progreso").Visibility = Visibility.Collapsed;
                Q<Button>("BtnEscanear").IsEnabled = Q<Button>("BtnDuplicados").IsEnabled = true;
            }
        }

        private async Task<bool> ScanAsync()
        {
            string where = ((Option)Q<ComboBox>("DondeEscanear").SelectedItem).Key;
            var targets = where == "" ? ScannerEngine.GetQuickUserFolders() : new List<string> { where };
            long minBytes = long.Parse((string)((ComboBoxItem)Q<ComboBox>("TamanoMinimo").SelectedItem).Tag) * 1024 * 1024;

            ScanResult result = null;
            bool finished = await RunAsync("Buscando archivos pesados…", async ct =>
            {
                await _loading; // hace falta saber qué hay instalado para marcar los archivos que le pertenecen
                result = await Task.Run(() =>
                {
                    var r = ScannerEngine.ScanTargets(targets, minBytes, ct, p => Dispatcher.BeginInvoke(new Action(() =>
                    {
                        Q<TextBlock>("ProgresoTexto").Text = string.Format("{0:N0} archivos revisados, {1} pesados ({2})", p.FilesScanned, p.LargeFilesFound, FormatHelper.FormatBytes(p.TotalLargeBytes));
                        Q<TextBlock>("ProgresoRuta").Text = p.CurrentPath;
                    })));
                    ScannerEngine.MarkOwners(r.Files, _games.Concat(_programs));
                    return r;
                });
            });
            if (result == null) return false;

            _lastScan = result;
            _duplicates = new List<DuplicateGroup>();
            _filesCategory = "all";
            Q<TextBlock>("ResumenArchivos").Text = string.Format("{0} archivos, {1}{2}", result.Files.Count, FormatHelper.FormatBytes(result.Files.Sum(f => f.SizeBytes)),
                finished ? "" : ". Búsqueda detenida: la lista está incompleta");
            Q<TextBlock>("ResumenCarpetas").Text = result.TopFolders.Count + " carpetas de más de 200 MB en el último escaneo";
            Section("carpetas").Badge = result.TopFolders.Count.ToString();
            Q<ListBox>("ListaCarpetas").ItemsSource = result.TopFolders;
            RenderScan();
            return finished;
        }

        private void RenderScan()
        {
            Section("archivos").Badge = _lastScan.Files.Count.ToString();
            Q<DockPanel>("FiltrosArchivos").Visibility = Visibility.Visible;
            RenderFileChips();
            RenderFiles();
            RenderDuplicates();
            RenderDrives();
        }

        private void RenderFileChips()
        {
            var chips = new List<Option> { new Option { Key = "all", Label = "Todos " + _lastScan.Files.Count } };
            foreach (var kv in ScannerEngine.CategoryLabels)
            {
                var files = _lastScan.Files.Where(f => f.Category == kv.Key).ToList();
                if (files.Count > 0) chips.Add(new Option { Key = kv.Key, Label = string.Format("{0} {1} ({2})", kv.Value, files.Count, FormatHelper.FormatBytes(files.Sum(f => f.SizeBytes))) });
            }
            if (chips.All(c => c.Key != _filesCategory)) _filesCategory = "all";
            FillChips("ChipsArchivos", chips, _filesCategory);
        }

        private void RenderFiles()
        {
            if (_lastScan == null) return;
            string q = Q<TextBox>("BuscarArchivos").Text.Trim();
            var list = _lastScan.Files.Where(f => (_filesCategory == "all" || f.Category == _filesCategory) && (q == "" || Matches(f.FullPath, q)));
            int sort = Q<ComboBox>("OrdenArchivos").SelectedIndex;
            Q<ListBox>("ListaArchivos").ItemsSource = (sort == 1 ? list.OrderBy(f => f.ModifiedDate) : sort == 2 ? list.OrderByDescending(f => f.ModifiedDate)
                : sort == 3 ? list.OrderBy(f => f.Name) : list.OrderByDescending(f => f.SizeBytes)).ToList();
            UpdateSelectionBars();
        }

        // ---------- Duplicados ----------

        private async Task FindDuplicatesAsync()
        {
            if (_lastScan == null && !await ScanAsync()) return;
            var files = _lastScan.Files.Where(f => f.CanRecycle).ToList();
            List<DuplicateGroup> found = null;
            await RunAsync("Comparando archivos…", async ct =>
                found = await Task.Run(() => SystemTools.FindDuplicates(files, ct, path => Dispatcher.BeginInvoke(new Action(() => Q<TextBlock>("ProgresoRuta").Text = path)))));
            if (found == null) return;
            _duplicates = found;
            RenderDuplicates();
            Q<TextBlock>("ResumenDuplicados").Text = found.Count == 0
                ? "No hay copias idénticas entre los " + files.Count + " archivos del último escaneo."
                : string.Format("{0} archivos con copias idénticas, {1} recuperables", found.Count, FormatHelper.FormatBytes(found.Sum(g => g.WastedBytes)));
        }

        private void RenderDuplicates()
        {
            Q<ListBox>("ListaDuplicados").ItemsSource = _duplicates.ToList();
            Section("duplicados").Badge = _duplicates.Count > 0 ? _duplicates.Count.ToString() : null;
            Q<Button>("BtnMarcarCopias").Visibility = Show(_duplicates.Count > 0);
            UpdateSelectionBars();
        }

        private IEnumerable<LargeFileItem> CurrentFiles()
        {
            if (_view == "duplicados") return _duplicates.SelectMany(g => g.Files);
            return _lastScan == null ? Enumerable.Empty<LargeFileItem>() : _lastScan.Files;
        }

        private void UpdateSelectionBars()
        {
            var files = _lastScan == null ? new List<LargeFileItem>() : _lastScan.Files.Where(f => f.IsSelected).ToList();
            var copies = _duplicates.SelectMany(g => g.Files).Where(f => f.IsSelected).ToList();
            Q<Border>("BarraSeleccion").Visibility = Show(files.Count > 0);
            Q<Border>("BarraDuplicados").Visibility = Show(copies.Count > 0);
            Q<TextBlock>("TextoSeleccion").Text = files.Count + " marcados, " + FormatHelper.FormatBytes(files.Sum(f => f.SizeBytes));
            Q<TextBlock>("TextoDuplicados").Text = copies.Count + " marcados, " + FormatHelper.FormatBytes(copies.Sum(f => f.SizeBytes));
        }

        private async Task RecycleSelectedAsync()
        {
            if (_view == "duplicados" && _duplicates.Any(g => g.Files.All(f => f.IsSelected)))
            {
                Toast("Has marcado todas las copias de un archivo. Deja al menos una sin marcar.");
                return;
            }
            var selected = CurrentFiles().Where(f => f.IsSelected && f.CanRecycle).ToList();
            if (selected.Count == 0) return;
            string size = FormatHelper.FormatBytes(selected.Sum(f => f.SizeBytes));
            if (!await ConfirmAsync("¿Enviar " + (selected.Count == 1 ? selected[0].Name : selected.Count + " archivos") + " a la Papelera?",
                size + ". Podrás restaurarlos desde la Papelera; el espacio se libera al vaciarla. Si alguno no cabe, Windows te preguntará antes de borrarlo.", "Enviar a la Papelera")) return;

            IntPtr hwnd = new WindowInteropHelper(this).Handle;
            var paths = selected.Select(f => f.FullPath).ToList();
            var result = await Task.Run(() => ScannerEngine.MoveFilesToRecycleBin(paths, hwnd));

            var gone = new HashSet<string>(paths.Where(p => !File.Exists(p)), StringComparer.OrdinalIgnoreCase);
            _lastScan.Files.RemoveAll(f => gone.Contains(f.FullPath));
            foreach (var g in _duplicates) g.Files.RemoveAll(f => gone.Contains(f.FullPath));
            _duplicates.RemoveAll(g => g.Files.Count < 2);
            RenderScan();
            Toast(result.Item1 + " en la Papelera." + (result.Item2 > 0 ? " " + result.Item2 + " no se pudieron mover: están en uso o protegidos." : ""));
            await ReloadAsync();
        }

        // ---------- Arranque ----------

        private void ToggleStartup(StartupItem item)
        {
            try { SystemTools.SetStartupEnabled(item, !item.Enabled); }
            catch (Exception ex)
            {
                if (!(ex is UnauthorizedAccessException || ex is System.Security.SecurityException)) throw;
                item.Enabled = item.Enabled; // devuelve la casilla a su estado real
                Toast(item.Name + " afecta a todos los usuarios. Para cambiarlo, abre EspacioLimpio como administrador.");
            }
        }

        // ---------- Avisos y diálogo ----------

        private void Toast(string text)
        {
            Q<TextBlock>("AvisoTexto").Text = text;
            Q<Border>("Aviso").Visibility = Visibility.Visible;
            _toastTimer.Stop();
            _toastTimer.Start();
        }

        private async Task<bool> ConfirmAsync(string title, string text, string yes)
        {
            if (_dialog != null) return false;
            var focus = Keyboard.FocusedElement;
            _dialog = new TaskCompletionSource<bool>();
            Q<TextBlock>("DialogoTitulo").Text = title;
            Q<TextBlock>("DialogoTexto").Text = text;
            Q<Button>("DialogoSi").Content = yes;
            Q<Grid>("Dialogo").Visibility = Visibility.Visible;
            Q<Grid>("Contenido").IsEnabled = false;
            Q<Button>("DialogoNo").Focus();
            bool answer = await _dialog.Task;
            _dialog = null;
            Q<Grid>("Dialogo").Visibility = Visibility.Collapsed;
            Q<Grid>("Contenido").IsEnabled = true;
            if (focus != null) focus.Focus();
            return answer;
        }

        private void CloseDialog(bool answer) { if (_dialog != null) _dialog.TrySetResult(answer); }

        // ---------- Bandeja, atajo global y ventana ----------

        private void SetupTray()
        {
            _tray.Icon = System.Drawing.Icon.ExtractAssociatedIcon(Assembly.GetExecutingAssembly().Location);
            _tray.Text = "EspacioLimpio";
            _tray.Visible = true;
            _tray.MouseClick += (s, e) => { if (e.Button == Forms.MouseButtons.Left) Reveal(); };
            var menu = new Forms.ContextMenuStrip();
            menu.Items.Add("Abrir EspacioLimpio");
            menu.Opening += (s, e) =>
            {
                menu.Items.Clear();
                foreach (var g in ByRecent(_games.Where(g => g.CanLaunch)).Take(6))
                {
                    var game = g;
                    menu.Items.Add(g.Name.Replace("&", "&&"), null, (a, b) => Launch(game));
                }
                if (menu.Items.Count > 0) menu.Items.Add("-");
                menu.Items.Add("Abrir EspacioLimpio", null, (a, b) => Reveal());
                menu.Items.Add("Salir", null, (a, b) => Exit());
            };
            _tray.ContextMenuStrip = menu;
        }

        public void Reveal()
        {
            Show();
            if (WindowState == WindowState.Minimized) WindowState = WindowState.Normal;
            Activate();
            if (_settings.Interface == "mini") { Q<TextBox>("BuscarMini").Focus(); Q<TextBox>("BuscarMini").SelectAll(); }
        }

        public void Exit()
        {
            _exiting = true;
            Close();
        }

        private void OnClosing(object sender, CancelEventArgs e)
        {
            if (_settings.CloseToTray && !_exiting)
            {
                e.Cancel = true;
                Hide();
                return;
            }
            if (_work != null) _work.Cancel();
            _tray.Dispose();
            Application.Current.Shutdown();
        }

        private IntPtr OnWindowMessage(IntPtr hwnd, int msg, IntPtr wParam, IntPtr lParam, ref bool handled)
        {
            if (msg == 0x0312) // WM_HOTKEY
            {
                if (IsVisible && IsActive) WindowState = WindowState.Minimized;
                else Reveal();
                handled = true;
            }
            return IntPtr.Zero;
        }

        private const uint MOD_ALT = 1, MOD_CONTROL = 2, MOD_NOREPEAT = 0x4000;

        [DllImport("user32.dll")]
        private static extern bool RegisterHotKey(IntPtr hwnd, int id, uint modifiers, uint key);

        [DllImport("dwmapi.dll")]
        private static extern int DwmSetWindowAttribute(IntPtr hwnd, int attribute, ref int value, int size);

        private static void SetCaption(IntPtr hwnd, int attribute, string hex)
        {
            Color c = Theme.ToColor(hex);
            int colorRef = c.R | c.G << 8 | c.B << 16;
            DwmSetWindowAttribute(hwnd, attribute, ref colorRef, sizeof(int));
        }
    }
}
