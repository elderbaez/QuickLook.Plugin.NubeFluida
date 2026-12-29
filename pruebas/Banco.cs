// Banco de pruebas: carga el complemento como lo hace QuickLook, lo mueve y guarda capturas.
// Uso: Banco.exe <QuickLook> <dll del complemento> <carpeta de capturas> <nube>...
using System;
using System.Diagnostics;
using System.IO;
using System.Linq;
using System.Reflection;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Controls.Primitives;
using System.Windows.Media;
using System.Windows.Media.Imaging;
using System.Windows.Threading;
using QuickLook.Common.Plugin;

internal static class Banco
{
    private const BindingFlags Todo = BindingFlags.Instance | BindingFlags.NonPublic | BindingFlags.Public;

    [STAThread]
    private static int Main(string[] args)
    {
        string ql = args[0];
        AppDomain.CurrentDomain.AssemblyResolve += (s, e) =>
        {
            string n = new AssemblyName(e.Name).Name + ".dll";
            string f = Directory.GetFiles(ql, n, SearchOption.AllDirectories).FirstOrDefault();
            return f == null ? null : Assembly.LoadFrom(f);
        };
        return Correr(args);
    }

    private static int Correr(string[] args)
    {
        new Application { ShutdownMode = ShutdownMode.OnExplicitShutdown };
        // El primer complemento que haya en la DLL: sirve también para medir el anterior (CADImport).
        Type tipo = Assembly.LoadFrom(args[1]).GetExportedTypes().First(t => !t.IsAbstract && typeof(IViewer).IsAssignableFrom(t));
        // Que las pruebas no toquen los ajustes de QuickLook del usuario.
        string ajustes = Path.Combine(Path.GetFullPath(args[2]), "ajustes") + "\\";
        if (Directory.Exists(ajustes)) Directory.Delete(ajustes, true);
        Directory.CreateDirectory(ajustes);
        typeof(ContextObject).Assembly.GetType("QuickLook.Common.Helpers.SettingHelper", true)
            .GetField("LocalDataPath", BindingFlags.Static | BindingFlags.Public | BindingFlags.NonPublic).SetValue(null, ajustes);
        string anterior = Environment.GetEnvironmentVariable("BANCO_ANTERIOR");
        if (anterior != null)
            Assembly.LoadFrom(anterior); // para probar el paso al complemento anterior
        int rapidas;
        if (int.TryParse(Environment.GetEnvironmentVariable("BANCO_RAPIDO"), out rapidas))
        {
            // Como pasar de archivo en archivo con las flechas: se cierra antes de que termine de abrir.
            for (int i = 0; i < rapidas; i++)
            {
                var q = (IViewer)Activator.CreateInstance(tipo);
                var x = new ContextObject();
                q.Prepare(args[3], x);
                q.View(args[3], x);
                Esperar(() => false, i % 4 * 40);
                q.Cleanup();
            }
            Esperar(() => false, 4000);
            GC.Collect(); GC.WaitForPendingFinalizers();
            Console.WriteLine("Memoria tras las aperturas cortadas: {0} MB", Process.GetCurrentProcess().PrivateMemorySize64 >> 20);
            Console.WriteLine("{0} aperturas cortadas sin fallos", rapidas);
        }
        int fallos = 0, n = 0;
        foreach (string plano in args.Skip(3))
        {
            try { Probar(tipo, plano, args[2], "p" + (++n)); }
            catch (Exception ex) { fallos++; Console.WriteLine("FALLO plano " + n + ": " + ex); }
        }
        GC.Collect(); GC.WaitForPendingFinalizers(); GC.Collect();
        Esperar(() => false, 800);
        Console.WriteLine("Memoria al acabar: {0} MB", Process.GetCurrentProcess().PrivateMemorySize64 >> 20);
        return fallos;
    }

    private static void Probar(Type tipo, string plano, string capturas, string nombre)
    {
        var p = (IViewer)Activator.CreateInstance(tipo);
        if (!p.CanHandle(plano)) throw new Exception("CanHandle = false");
        var c = new ContextObject();
        var r = Stopwatch.StartNew();
        p.Prepare(plano, c);
        c.IsBusy = true;
        var w = new Window { Left = -5000, Top = 0, Width = 1300, Height = 900, WindowStyle = WindowStyle.None, ShowInTaskbar = false, ShowActivated = false };
        w.Show();
        p.View(plano, c);
        w.Content = c.ViewerContent;
        DependencyPropertyChanged(c, w);
        Esperar(() => !c.IsBusy, 180000);
        Console.WriteLine("{0}: primera imagen en {1} ms, contenido {2}, memoria {3} MB", nombre, r.ElapsedMilliseconds,
            c.ViewerContent.GetType().Name, Process.GetCurrentProcess().PrivateMemorySize64 >> 20);
        Esperar(() => false, 200);
        Capturar(w, Path.Combine(capturas, nombre + "_0.png"));
        if (c.ViewerContent.GetType().Name != "Visor")
        {
            p.Cleanup();
            w.Close();
            return;
        }
        object visor = c.ViewerContent;
        object lienzo = visor.GetType().GetField("_lienzo", Todo).GetValue(visor);
        Type tl = lienzo.GetType();
        FieldInfo info = tl.GetField("Info"), hecha = tl.GetField("_hecha", Todo);
        Func<string, object> dato = campo => info.FieldType.GetField(campo).GetValue(info.GetValue(lienzo));
        Esperar(() => (uint)dato("Estado") != 0, 180000);
        Console.WriteLine("{0}: completa en {1} ms: estado {2}, {3} de {4} puntos, memoria {5} MB", nombre, r.ElapsedMilliseconds,
            dato("Estado"), dato("Guardados"), dato("Total"), Process.GetCurrentProcess().PrivateMemorySize64 >> 20);
        Esperar(() => false, 1200);
        Capturar(w, Path.Combine(capturas, nombre + "_1.png"));

        Action<string, object[]> hacer = (metodo, a) =>
        {
            object antes = hecha.GetValue(lienzo);
            tl.GetMethod(metodo, Todo | BindingFlags.Public).Invoke(lienzo, a);
            Esperar(() => hecha.GetValue(lienzo) != antes, 20000);
        };
        // Cambiar el pivote del giro no debe mover la imagen.
        var con = new object[] { Foco((FrameworkElement)lienzo), null };
        if ((bool)tl.GetMethod("Tocado", Todo).Invoke(lienzo, con))
        {
            int[] antes = Pixeles(w);
            tl.GetMethod("Pivotar", Todo).Invoke(lienzo, new[] { con[1] });
            hacer("Pedir", new object[0]);
            int[] despues = Pixeles(w);
            Console.WriteLine("{0}: al cambiar de pivote cambian {1} píxeles de {2}", nombre, antes.Where((x, i) => x != despues[i]).Count(), antes.Length);
        }
        else
            Console.WriteLine("{0}: nada bajo el punto para pivotar", nombre);
        // Cuánto tarda cada imagen mientras se gira (con menos puntos) y al soltar.
        double total = 0, peor = 0;
        for (int i = 0; i < 20; i++)
        {
            var t = Stopwatch.StartNew();
            hacer("Girar", new object[] { 9.0, i < 10 ? 2.0 : -2.0 });
            total += t.Elapsed.TotalMilliseconds;
            peor = Math.Max(peor, t.Elapsed.TotalMilliseconds);
        }
        var q = Stopwatch.StartNew();
        object previa = hecha.GetValue(lienzo);
        Esperar(() => hecha.GetValue(lienzo) != previa, 5000);
        Console.WriteLine("{0}: girando {1:0} ms de media, el peor {2:0}; imagen completa {3:0} ms después", nombre, total / 20, peor, q.Elapsed.TotalMilliseconds);

        var raiz = (Grid)((UserControl)visor).Content;
        Action<string> pulsar = boton =>
        {
            ((Button)raiz.FindName(boton)).RaiseEvent(new RoutedEventArgs(ButtonBase.ClickEvent));
            Esperar(() => false, 700);
        };
        pulsar("planta");
        Capturar(w, Path.Combine(capturas, nombre + "_2.png"));
        pulsar("color");
        Capturar(w, Path.Combine(capturas, nombre + "_3.png"));
        pulsar("iso");
        var fe = (FrameworkElement)lienzo;
        for (int i = 0; i < 5; i++)
            hacer("Zoom", new object[] { Factor(), Foco(fe) });
        Esperar(() => false, 700);
        Capturar(w, Path.Combine(capturas, nombre + "_4.png"));
        pulsar("proyeccion");
        pulsar("fondo");
        Capturar(w, Path.Combine(capturas, nombre + "_5.png"));
        pulsar("proyeccion");
        pulsar("fondo");
        p.Cleanup();
        w.Close();
    }

    // Hacia dónde acercar, en fracciones de la ventana: variable BANCO_FOCO="x y".
    private static Point Foco(FrameworkElement fe)
    {
        string[] v = (Environment.GetEnvironmentVariable("BANCO_FOCO") ?? "0.45 0.55").Split(' ');
        var c = System.Globalization.CultureInfo.InvariantCulture;
        return new Point(fe.ActualWidth * double.Parse(v[0], c), fe.ActualHeight * double.Parse(v[1], c));
    }

    private static double Factor()
    {
        return double.Parse(Environment.GetEnvironmentVariable("BANCO_FACTOR") ?? "1.6", System.Globalization.CultureInfo.InvariantCulture);
    }

    // Sigue los cambios de ViewerContent, como la ventana de QuickLook.
    private static void DependencyPropertyChanged(ContextObject c, Window w)
    {
        c.PropertyChanged += (s, e) =>
        {
            if (e.PropertyName == "ViewerContent")
                w.Content = c.ViewerContent;
        };
    }

    private static void Esperar(Func<bool> listo, int ms)
    {
        var r = Stopwatch.StartNew();
        while (!listo() && r.ElapsedMilliseconds < ms)
        {
            var marco = new DispatcherFrame();
            var reloj = new DispatcherTimer(DispatcherPriority.Background) { Interval = TimeSpan.FromMilliseconds(2) };
            reloj.Tick += (s, e) => { reloj.Stop(); marco.Continue = false; };
            reloj.Start();
            Dispatcher.PushFrame(marco);
        }
    }

    private static int[] Pixeles(Window w)
    {
        Esperar(() => false, 200);
        var raiz = (FrameworkElement)w.Content;
        var b = new RenderTargetBitmap((int)raiz.ActualWidth, (int)raiz.ActualHeight, 96, 96, PixelFormats.Pbgra32);
        b.Render(raiz);
        var p = new int[b.PixelWidth * b.PixelHeight];
        b.CopyPixels(p, b.PixelWidth * 4, 0);
        return p;
    }

    private static void Capturar(Window w, string ruta)
    {
        var raiz = (FrameworkElement)w.Content;
        var b = new RenderTargetBitmap((int)raiz.ActualWidth, (int)raiz.ActualHeight, 96, 96, PixelFormats.Pbgra32);
        b.Render(raiz);
        var cod = new PngBitmapEncoder();
        cod.Frames.Add(BitmapFrame.Create(b));
        using (var f = File.Create(ruta)) cod.Save(f);
    }
}
