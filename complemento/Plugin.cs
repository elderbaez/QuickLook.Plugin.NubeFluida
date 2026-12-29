using System;
using System.Globalization;
using System.IO;
using System.Reflection;
using System.Runtime.Versioning;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Threading;
using QuickLook.Common.Plugin;

[assembly: AssemblyTitle("QuickLook.Plugin.NubeFluida")]
[assembly: AssemblyDescription("Vista previa de nubes de puntos LAS, LAZ y E57")]
[assembly: AssemblyVersion("0.1.0.0")]
[assembly: TargetFramework(".NETFramework,Version=v4.6.2")]

namespace QuickLook.Plugin.NubeFluida
{
    internal static class Textos
    {
        private static readonly bool Es = CultureInfo.CurrentUICulture.TwoLetterISOLanguageName == "es";

        public static readonly string Planta = Es ? "Planta" : "Top";
        public static readonly string Isometrica = "3D";
        public static readonly string Color = "Color";
        public static readonly string[] Modos = Es
            ? new[] { "real", "altura", "intensidad", "clase" }
            : new[] { "RGB", "height", "intensity", "class" };
        public static readonly string Punto = Es ? "Punto" : "Point";
        public static readonly string Perspectiva = Es ? "Perspectiva" : "Perspective";
        public static readonly string Ortogonal = Es ? "Ortogonal" : "Orthographic";
        public static readonly string Fondo = Es ? "Fondo" : "Background";
        public static readonly string Ajustar = Es ? "Ajustar" : "Fit";
        public static readonly string Puntos = Es ? "puntos" : "points";
        public static readonly string Cargando = Es ? "cargando" : "loading";
        public static readonly string Muestra = Es ? "se muestran" : "showing";
        public static readonly string NoSePuede = Es ? "Esta nube no se puede mostrar" : "This point cloud cannot be shown";
    }

    public sealed class Plugin : IViewer
    {
        private Visor _visor;
        private ContextObject _context;
        /// <summary>Cambia en cada Cleanup: lo que se estaba abriendo para antes se descarta.</summary>
        private int _turno;

        public int Priority { get { return 100; } }

        public void Init()
        {
        }

        public bool CanHandle(string path)
        {
            return Environment.Is64BitProcess
                && (path.EndsWith(".las", StringComparison.OrdinalIgnoreCase) || path.EndsWith(".laz", StringComparison.OrdinalIgnoreCase)
                    || path.EndsWith(".e57", StringComparison.OrdinalIgnoreCase))
                && File.Exists(path);
        }

        public void Prepare(string path, ContextObject context)
        {
            _context = context;
            context.SetPreferredSizeFit(new Size(1600, 1000), 0.85);
        }

        public void View(string path, ContextObject context)
        {
            int turno = _turno;
            context.Title = Path.GetFileName(path);
            context.ViewerContent = new Grid();
            Dispatcher hilo = Dispatcher.CurrentDispatcher;
            Documento.Hilo("abrir", () =>
            {
                Documento doc = null;
                string error = null;
                try
                {
                    doc = Documento.Abrir(path);
                }
                catch (Exception ex)
                {
                    error = ex.Message;
                }
                hilo.BeginInvoke(new Action(() => Abierto(turno, doc, error)));
            });
        }

        private void Abierto(int turno, Documento doc, string error)
        {
            if (turno != _turno || _context == null)
            {
                if (doc != null)
                    doc.Soltar();
                return;
            }
            if (doc == null)
            {
                Fallo(error);
                return;
            }
            _visor = new Visor(doc);
            doc.Soltar(); // el lienzo ya se ha quedado con él
            ContextObject context = _context;
            _visor.Lista += () => context.IsBusy = false;
            _visor.Fallo += e => { if (turno == _turno) Fallo(e); };
            context.ViewerContent = _visor;
        }

        private void Fallo(string error)
        {
            if (_visor != null)
                _visor.Cerrar();
            _visor = null;
            var texto = new TextBlock
            {
                Text = Textos.NoSePuede + "\n\n" + error,
                TextWrapping = TextWrapping.Wrap,
                TextAlignment = TextAlignment.Center,
                VerticalAlignment = VerticalAlignment.Center,
                Margin = new Thickness(40),
            };
            texto.SetResourceReference(TextBlock.ForegroundProperty, "WindowTextForeground");
            _context.ViewerContent = texto;
            _context.IsBusy = false;
        }

        public void Cleanup()
        {
            _turno++;
            if (_visor != null)
                _visor.Cerrar();
            _visor = null;
            _context = null;
        }
    }
}
