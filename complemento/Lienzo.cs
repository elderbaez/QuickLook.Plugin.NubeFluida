using System;
using System.Threading;
using System.Windows;
using System.Windows.Input;
using System.Windows.Media;
using System.Windows.Media.Imaging;
using System.Windows.Threading;

namespace QuickLook.Plugin.NubeFluida
{
    /// <summary>
    /// La nube, con giro, desplazamiento y zoom. Se pinta en otro hilo; mientras se mueve se dibujan
    /// menos puntos y al soltar se dibujan todos.
    /// </summary>
    internal sealed class Lienzo : FrameworkElement
    {
        private const double Margen = 24;
        private const double CampoVertical = 40 * Math.PI / 180;
        private const uint PuntosEnMovimiento = 1500000;

        private sealed class Imagen
        {
            public Vista Vista;
            public BitmapSource Mapa;
            public float[] Profundidad;
            public int Camara; // para saber si la cámara sigue donde estaba
        }

        private readonly Documento _doc;
        private readonly object _cerrojo = new object();
        private Vista? _pedida;
        private int _camaraPedida;
        private Imagen _hecha;
        private bool _cerrado, _avisado;

        // Cámara: acimut y elevación, pivote en el archivo y su posición respecto a la cámara.
        private double _acimut = 0.5, _elevacion = 0.62;
        private double[] _pivote = new double[3];
        private double[] _t = { 0, 0, 100 };
        private double _distanciaOrto = 100, _distanciaAjuste = 100;
        private int _camara;
        private bool _ajustado = true; // mientras no se toque, se vuelve a encuadrar al llegar puntos

        private bool _claro, _ortogonal, _moviendo, _colorElegido;
        private uint _modo = 1, _tam;
        private Point? _agarre;
        private bool _girando;

        private readonly DispatcherTimer _sondeo;
        private readonly DispatcherTimer _reposo;
        private uint _version = uint.MaxValue;

        public Info Info;
        public string Error = "";

        /// <summary>Ya se ven puntos (o no los va a haber).</summary>
        public event Action Lista;
        /// <summary>Cambiaron los datos de la nube.</summary>
        public event Action Cambio;

        public Lienzo(Documento doc, bool claro, bool ortogonal, uint tam)
        {
            _doc = doc.Tomar();
            _claro = claro;
            _ortogonal = ortogonal;
            _tam = tam;
            ClipToBounds = true;
            Cursor = Cursors.Cross;

            _sondeo = new DispatcherTimer(DispatcherPriority.Background) { Interval = TimeSpan.FromMilliseconds(100) };
            _sondeo.Tick += (s, e) => Sondear();
            _reposo = new DispatcherTimer { Interval = TimeSpan.FromMilliseconds(180) };
            _reposo.Tick += (s, e) =>
            {
                if (_agarre != null)
                    return;
                _reposo.Stop();
                _moviendo = false;
                Pedir();
            };
            Documento.Hilo("pintar", Pintor);
            _sondeo.Start();
        }

        public bool Claro
        {
            get { return _claro; }
            set { _claro = value; Pedir(); }
        }

        public uint Modo
        {
            get { return _modo; }
            set { _modo = value; _colorElegido = true; Pedir(); }
        }

        public uint Tam
        {
            get { return _tam; }
            set { _tam = value; Pedir(); }
        }

        public bool Ortogonal
        {
            get { return _ortogonal; }
            set
            {
                if (value == _ortogonal)
                    return;
                if (value)
                    _distanciaOrto = Math.Max(_t[2], 1e-3);
                else
                    _t[2] = _distanciaOrto;
                _ortogonal = value;
                _camara++;
                Pedir();
            }
        }

        public void Cerrar()
        {
            _sondeo.Stop();
            _reposo.Stop();
            lock (_cerrojo)
            {
                _cerrado = true;
                Monitor.Pulse(_cerrojo);
            }
            _hecha = null;
        }

        private void Sondear()
        {
            Info = _doc.Leer(out Error);
            if (Info.Version != _version)
            {
                _version = Info.Version;
                if (!_colorElegido)
                    _modo = (Info.Datos & Info.HayColor) != 0 ? 0u : 1u;
                if (_ajustado)
                    Encuadrar();
                Pedir();
                if (Cambio != null)
                    Cambio();
            }
            else if (Info.Estado != Info.Cargando)
                _sondeo.Stop();
        }

        private double Puntos { get { return VisualTreeHelper.GetDpi(this).DpiScaleX; } }
        private int AnchoPx { get { return (int)Math.Ceiling(ActualWidth * Puntos); } }
        private int AltoPx { get { return (int)Math.Ceiling(ActualHeight * Puntos); } }
        private double Focal { get { return Math.Max(1, AltoPx) / 2.0 / Math.Tan(CampoVertical / 2); } }

        /// <summary>Píxeles por unidad a la profundidad del pivote.</summary>
        private double EscalaPivote { get { return Focal / Math.Max(_ortogonal ? _distanciaOrto : _t[2], 1e-3); } }

        /// <summary>Filas derecha, arriba y adelante. El eje Z del archivo es la vertical.</summary>
        private double[] Rotacion()
        {
            double ca = Math.Cos(_acimut), sa = Math.Sin(_acimut);
            double ce = Math.Cos(_elevacion), se = Math.Sin(_elevacion);
            return new[]
            {
                ca, sa, 0,
                -sa * se, ca * se, ce,
                -sa * ce, ca * ce, -se,
            };
        }

        private void Encuadrar()
        {
            if (AnchoPx <= 0 || AltoPx <= 0 || Info.Guardados == 0)
                return;
            double[] min = Info.EncMin, max = Info.EncMax;
            if (min == null || !(min[0] <= max[0]))
                return;
            double[] r = Rotacion();
            double f = Focal;
            double mw = Math.Max(1, AnchoPx / 2.0 - Margen), mh = Math.Max(1, AltoPx / 2.0 - Margen);
            _pivote = new[] { (min[0] + max[0]) / 2, (min[1] + max[1]) / 2, (min[2] + max[2]) / 2 };
            double d = 0.1, escala = double.MaxValue;
            for (int i = 0; i < 8; i++)
            {
                double[] q = Esquina(r, min, max, i);
                double cx = Math.Abs(q[0]), cy = Math.Abs(q[1]), cz = q[2];
                d = Math.Max(d, Math.Max(cx * f / mw, cy * f / mh) - cz);
                escala = Math.Min(escala, Math.Min(mw / Math.Max(cx, 1e-9), mh / Math.Max(cy, 1e-9)));
            }
            _distanciaOrto = Math.Max(f / Math.Min(escala, 1e9), 1e-3);
            _t = new[] { 0, 0, _ortogonal ? _distanciaOrto : d };
            // En perspectiva lo cercano abulta más: se centra lo proyectado y se vuelve a ajustar.
            for (int vuelta = 0; vuelta < 4 && !_ortogonal; vuelta++)
            {
                double u0 = double.MaxValue, u1 = double.MinValue, v0 = double.MaxValue, v1 = double.MinValue;
                for (int i = 0; i < 8; i++)
                {
                    double[] q = Esquina(r, min, max, i);
                    double z = Math.Max(q[2] + _t[2], 0.05);
                    double u = (q[0] + _t[0]) / z, v = (q[1] + _t[1]) / z;
                    u0 = Math.Min(u0, u); u1 = Math.Max(u1, u);
                    v0 = Math.Min(v0, v); v1 = Math.Max(v1, v);
                }
                _t[0] -= (u0 + u1) / 2 * _t[2];
                _t[1] -= (v0 + v1) / 2 * _t[2];
                double sobra = Math.Max((u1 - u0) / 2 * f / mw, (v1 - v0) / 2 * f / mh);
                _t[2] *= sobra;
                _t[0] *= sobra;
                _t[1] *= sobra;
            }
            d = _t[2];
            _distanciaAjuste = _ortogonal ? _distanciaOrto : d;
            _camara++;
        }

        /// <summary>La esquina i de la caja, girada y medida desde el pivote.</summary>
        private double[] Esquina(double[] r, double[] min, double[] max, int i)
        {
            double x = ((i & 1) == 0 ? min[0] : max[0]) - _pivote[0];
            double y = ((i & 2) == 0 ? min[1] : max[1]) - _pivote[1];
            double z = ((i & 4) == 0 ? min[2] : max[2]) - _pivote[2];
            return new[] { r[0] * x + r[1] * y + r[2] * z, r[3] * x + r[4] * y + r[5] * z, r[6] * x + r[7] * y + r[8] * z };
        }

        public void Ajustar()
        {
            _ajustado = true;
            Encuadrar();
            Pedir();
        }

        public void Planta()
        {
            _acimut = 0;
            _elevacion = Math.PI / 2;
            Ajustar();
        }

        public void Isometrica()
        {
            _acimut = Math.PI / 4;
            _elevacion = Math.Atan(1 / Math.Sqrt(2));
            Ajustar();
        }

        /// <summary>Encarga la imagen de la cámara actual.</summary>
        public void Pedir()
        {
            int w = AnchoPx, h = AltoPx;
            if (w <= 0 || h <= 0)
                return;
            var v = new Vista
            {
                R = Rotacion(),
                Pivote = (double[])_pivote.Clone(),
                T = (double[])_t.Clone(),
                Escala = _ortogonal ? Focal / _distanciaOrto : Focal,
                Ortogonal = _ortogonal ? 1u : 0u,
                Ancho = (uint)w,
                Alto = (uint)h,
                Tam = _tam == 0 ? 0 : (uint)Math.Max(1, Math.Round(_tam * Puntos)),
                Modo = _modo,
                Claro = _claro ? 1u : 0u,
                Maximo = _moviendo ? PuntosEnMovimiento : 0,
            };
            lock (_cerrojo)
            {
                _pedida = v;
                _camaraPedida = _camara;
                Monitor.Pulse(_cerrojo);
            }
        }

        private void Pintor()
        {
            byte[] datos = null;
            try
            {
                while (true)
                {
                    Vista v;
                    int camara;
                    lock (_cerrojo)
                    {
                        while (_pedida == null && !_cerrado)
                            Monitor.Wait(_cerrojo);
                        if (_cerrado)
                            return;
                        v = _pedida.Value;
                        camara = _camaraPedida;
                        _pedida = null;
                    }
                    var imagen = new Imagen { Vista = v, Camara = camara };
                    try
                    {
                        int pixeles = checked((int)v.Ancho * (int)v.Alto);
                        if (datos == null || datos.Length != pixeles * 4)
                            datos = new byte[pixeles * 4];
                        var profundidad = new float[pixeles];
                        if (_doc.Pintar(ref v, datos, profundidad))
                        {
                            imagen.Mapa = BitmapSource.Create((int)v.Ancho, (int)v.Alto, 96, 96, PixelFormats.Bgr32, null, datos, (int)v.Ancho * 4);
                            imagen.Mapa.Freeze();
                            imagen.Profundidad = profundidad;
                        }
                    }
                    catch (Exception)
                    {
                        // Sin memoria: se queda la imagen anterior.
                    }
                    // La siguiente no empieza hasta que esta está en pantalla.
                    Dispatcher.Invoke(DispatcherPriority.Render, new Action(() => Terminado(imagen)));
                }
            }
            catch (Exception)
            {
                // La ventana se está cerrando.
            }
            finally
            {
                _doc.Soltar();
                // QuickLook se queda residente: que no retenga las imágenes de la nube ya cerrada.
                GC.Collect();
            }
        }

        private void Terminado(Imagen i)
        {
            if (_cerrado || i.Mapa == null)
                return;
            _hecha = i;
            InvalidateVisual();
            if (!_avisado && (Info.Guardados > 0 || Info.Estado != Info.Cargando))
            {
                _avisado = true;
                if (Lista != null)
                    Lista();
            }
        }

        protected override void OnRender(DrawingContext dc)
        {
            var fondo = _claro ? Color.FromRgb(255, 255, 255) : Color.FromRgb(33, 40, 48);
            dc.DrawRectangle(new SolidColorBrush(fondo), null, new Rect(RenderSize));
            if (_hecha == null)
                return;
            double p = Puntos;
            dc.DrawImage(_hecha.Mapa, new Rect(0, 0, _hecha.Vista.Ancho / p, _hecha.Vista.Alto / p));
        }

        protected override void OnRenderSizeChanged(SizeChangedInfo info)
        {
            base.OnRenderSizeChanged(info);
            if (_ajustado)
                Encuadrar();
            Pedir();
        }

        protected override void OnDpiChanged(DpiScale antes, DpiScale ahora)
        {
            base.OnDpiChanged(antes, ahora);
            Pedir();
        }

        /// <summary>Coordenadas de cámara del punto que se ve en p (o cerca); false si no hay ninguno.</summary>
        private bool Tocado(Point p, out double[] q)
        {
            q = null;
            Imagen i = _hecha;
            if (i == null || i.Profundidad == null || i.Camara != _camara)
                return false;
            int w = (int)i.Vista.Ancho, h = (int)i.Vista.Alto;
            int cx = (int)(p.X * Puntos), cy = (int)(p.Y * Puntos);
            int mejor = int.MaxValue;
            double mx = 0, my = 0, mz = 0;
            const int radio = 24;
            for (int y = Math.Max(0, cy - radio); y < Math.Min(h, cy + radio + 1); y++)
                for (int x = Math.Max(0, cx - radio); x < Math.Min(w, cx + radio + 1); x++)
                {
                    float z = i.Profundidad[y * w + x];
                    int d = (x - cx) * (x - cx) + (y - cy) * (y - cy);
                    if (d < mejor && !float.IsInfinity(z))
                    {
                        mejor = d;
                        mx = x + 0.5;
                        my = y + 0.5;
                        mz = z;
                    }
                }
            if (mejor == int.MaxValue)
                return false;
            double k = i.Vista.Ortogonal != 0 ? i.Vista.Escala : i.Vista.Escala / mz;
            q = new[] { (mx - w / 2.0) / k, -(my - h / 2.0) / k, mz };
            return true;
        }

        /// <summary>El pivote pasa a ser el punto q (en coordenadas de cámara) sin que la imagen cambie.</summary>
        private void Pivotar(double[] q)
        {
            double[] r = Rotacion();
            double dx = q[0] - _t[0], dy = q[1] - _t[1], dz = q[2] - _t[2];
            for (int k = 0; k < 3; k++)
                _pivote[k] += r[k] * dx + r[3 + k] * dy + r[6 + k] * dz;
            _t = (double[])q.Clone();
        }

        private void Mover()
        {
            _ajustado = false;
            _moviendo = true;
            _camara++;
            _reposo.Stop();
            _reposo.Start();
            Pedir();
        }

        /// <summary>Acerca (k &gt; 1) o aleja dejando quieto lo que hay en p.</summary>
        public void Zoom(double k, Point p)
        {
            double[] q;
            if (!Tocado(p, out q))
            {
                double s = EscalaPivote;
                q = new[] { (p.X * Puntos - AnchoPx / 2.0) / s, -(p.Y * Puntos - AltoPx / 2.0) / s, _t[2] };
            }
            double paso = 1 / k - 1;
            if (_ortogonal)
            {
                double d = _distanciaOrto / k;
                if (d < _distanciaAjuste * 1e-4 || d > _distanciaAjuste * 20)
                    return;
                _distanciaOrto = d;
                _t[0] += q[0] * paso;
                _t[1] += q[1] * paso;
            }
            else
            {
                double cerca = q[2] / k;
                if (cerca < 0.1 || cerca > _distanciaAjuste * 20)
                    return;
                for (int i = 0; i < 3; i++)
                    _t[i] += q[i] * paso;
                // El pivote no puede quedar detrás de la cámara.
                if (_t[2] < 0.1)
                    Pivotar(new[] { q[0] / k, q[1] / k, cerca });
            }
            Mover();
        }

        public void ZoomCentrado(double k)
        {
            Zoom(k, new Point(ActualWidth / 2, ActualHeight / 2));
        }

        public void Desplazar(double dx, double dy)
        {
            double s = EscalaPivote;
            _t[0] += dx * Puntos / s;
            _t[1] -= dy * Puntos / s;
            Mover();
        }

        public void Girar(double dx, double dy)
        {
            _acimut -= dx * 0.007;
            _elevacion = Math.Max(-Math.PI / 2, Math.Min(Math.PI / 2, _elevacion + dy * 0.007));
            Mover();
        }

        protected override void OnMouseWheel(MouseWheelEventArgs e)
        {
            e.Handled = true;
            Zoom(Math.Pow(1.25, e.Delta / 120.0), e.GetPosition(this));
        }

        protected override void OnMouseDown(MouseButtonEventArgs e)
        {
            e.Handled = true;
            if (e.ChangedButton == MouseButton.Left && e.ClickCount == 2)
            {
                Ajustar();
                return;
            }
            _agarre = e.GetPosition(this);
            _girando = e.ChangedButton == MouseButton.Left && (Keyboard.Modifiers & ModifierKeys.Shift) == 0;
            double[] q;
            // Se gira alrededor de lo que hay bajo el cursor.
            if (_girando && Tocado(_agarre.Value, out q))
            {
                Pivotar(q);
                _camara++;
            }
            CaptureMouse();
            Cursor = _girando ? Cursors.Hand : Cursors.SizeAll;
        }

        protected override void OnMouseMove(MouseEventArgs e)
        {
            if (_agarre == null)
                return;
            Point p = e.GetPosition(this);
            Point a = _agarre.Value;
            if (p == a)
                return;
            _agarre = p;
            if (_girando)
                Girar(p.X - a.X, p.Y - a.Y);
            else
                Desplazar(p.X - a.X, p.Y - a.Y);
        }

        protected override void OnMouseUp(MouseButtonEventArgs e)
        {
            e.Handled = true;
            if (_agarre != null)
                ReleaseMouseCapture();
        }

        protected override void OnLostMouseCapture(MouseEventArgs e)
        {
            _agarre = null;
            Cursor = Cursors.Cross;
            if (_moviendo)
                _reposo.Start();
        }
    }
}
