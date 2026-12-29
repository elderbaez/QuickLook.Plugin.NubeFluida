using System;
using System.Globalization;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Input;
using System.Windows.Markup;
using QuickLook.Common.Helpers;

namespace QuickLook.Plugin.NubeFluida
{
    /// <summary>El lienzo con sus botones y la línea de datos.</summary>
    internal sealed class Visor : UserControl
    {
        private const string Dominio = "QuickLook.Plugin.NubeFluida";

        // Colores propios (no los del tema) para que se lean sobre fondo oscuro y claro.
        private const string Xaml = @"
<Grid xmlns='http://schemas.microsoft.com/winfx/2006/xaml/presentation'
      xmlns:x='http://schemas.microsoft.com/winfx/2006/xaml'>
  <Grid.Resources>
    <Style x:Key='boton' TargetType='ButtonBase'>
      <Setter Property='Focusable' Value='False'/>
      <Setter Property='Cursor' Value='Hand'/>
      <Setter Property='Foreground' Value='White'/>
      <Setter Property='FontSize' Value='12'/>
      <Setter Property='Margin' Value='4,0,0,0'/>
      <Setter Property='Template'>
        <Setter.Value>
          <ControlTemplate TargetType='ButtonBase'>
            <Border x:Name='f' Background='#D0303843' BorderBrush='#60FFFFFF' BorderThickness='1' CornerRadius='3' Padding='10,4'>
              <ContentPresenter/>
            </Border>
            <ControlTemplate.Triggers>
              <Trigger Property='IsMouseOver' Value='True'>
                <Setter TargetName='f' Property='Background' Value='#FF1F6FD6'/>
              </Trigger>
            </ControlTemplate.Triggers>
          </ControlTemplate>
        </Setter.Value>
      </Setter>
    </Style>
  </Grid.Resources>
  <Grid x:Name='zona'/>
  <WrapPanel x:Name='botones' HorizontalAlignment='Right' VerticalAlignment='Top' Margin='8'>
    <Button x:Name='planta' Style='{StaticResource boton}'/>
    <Button x:Name='iso' Style='{StaticResource boton}'/>
    <Button x:Name='color' Style='{StaticResource boton}'/>
    <Button x:Name='punto' Style='{StaticResource boton}'/>
    <Button x:Name='proyeccion' Style='{StaticResource boton}'/>
    <Button x:Name='fondo' Style='{StaticResource boton}'/>
    <Button x:Name='ajustar' Style='{StaticResource boton}'/>
  </WrapPanel>
  <Border HorizontalAlignment='Left' VerticalAlignment='Bottom' Margin='8' Background='#D0303843' CornerRadius='3' Padding='10,4' IsHitTestVisible='False'>
    <TextBlock x:Name='datos' Foreground='White' FontSize='12' TextWrapping='Wrap'/>
  </Border>
</Grid>";

        private static readonly uint[] Tamanos = { 0, 1, 2, 3, 5 };

        private readonly Lienzo _lienzo;
        private readonly TextBlock _datos;
        private readonly Button _color, _punto, _proyeccion;

        public event Action Lista;
        /// <summary>No se llegó a leer ningún punto.</summary>
        public event Action<string> Fallo;

        public Visor(Documento doc)
        {
            Focusable = true;
            FocusVisualStyle = null;

            var raiz = (Grid)XamlReader.Parse(Xaml);
            Content = raiz;
            _datos = (TextBlock)raiz.FindName("datos");

            _lienzo = new Lienzo(doc,
                SettingHelper.Get("FondoClaro", false, Dominio),
                SettingHelper.Get("Ortogonal", false, Dominio),
                (uint)SettingHelper.Get("Punto", 0, Dominio));
            _lienzo.Lista += () => { if (Lista != null) Lista(); };
            _lienzo.Cambio += Actualizar;
            ((Grid)raiz.FindName("zona")).Children.Add(_lienzo);

            Boton(raiz, "planta", Textos.Planta, _lienzo.Planta);
            Boton(raiz, "iso", Textos.Isometrica, _lienzo.Isometrica);
            _color = Boton(raiz, "color", "", CambiarColor);
            _punto = Boton(raiz, "punto", "", () =>
            {
                _lienzo.Tam = Tamanos[(Array.IndexOf(Tamanos, _lienzo.Tam) + 1) % Tamanos.Length];
                SettingHelper.Set("Punto", (int)_lienzo.Tam, Dominio);
                Rotular();
            });
            _proyeccion = Boton(raiz, "proyeccion", "", () =>
            {
                _lienzo.Ortogonal = !_lienzo.Ortogonal;
                SettingHelper.Set("Ortogonal", _lienzo.Ortogonal, Dominio);
                Rotular();
            });
            Boton(raiz, "fondo", Textos.Fondo, () =>
            {
                _lienzo.Claro = !_lienzo.Claro;
                SettingHelper.Set("FondoClaro", _lienzo.Claro, Dominio);
            });
            Boton(raiz, "ajustar", Textos.Ajustar, _lienzo.Ajustar);
            Rotular();
        }

        private static Button Boton(Grid raiz, string nombre, string texto, Action accion)
        {
            var b = (Button)raiz.FindName(nombre);
            b.Content = texto;
            b.Click += (s, e) => accion();
            return b;
        }

        private void CambiarColor()
        {
            uint datos = _lienzo.Info.Datos;
            uint modo = _lienzo.Modo;
            do
                modo = (modo + 1) % 4;
            while ((modo == 0 && (datos & Info.HayColor) == 0)
                || (modo == 2 && (datos & Info.HayIntensidad) == 0)
                || (modo == 3 && (datos & Info.HayClase) == 0));
            _lienzo.Modo = modo;
            Rotular();
        }

        private void Rotular()
        {
            _color.Content = Textos.Color + ": " + Textos.Modos[_lienzo.Modo];
            _punto.Content = Textos.Punto + ": " + (_lienzo.Tam == 0 ? "auto" : _lienzo.Tam.ToString());
            _proyeccion.Content = _lienzo.Ortogonal ? Textos.Ortogonal : Textos.Perspectiva;
        }

        private void Actualizar()
        {
            Info i = _lienzo.Info;
            Rotular();
            if (i.Estado == Info.Fallida && i.Guardados == 0)
            {
                if (Fallo != null)
                    Fallo(_lienzo.Error);
                return;
            }
            CultureInfo c = CultureInfo.CurrentCulture;
            string texto = i.Total.ToString("N0", c) + " " + Textos.Puntos;
            if (i.Max[0] >= i.Min[0])
                texto += string.Format(c, "  ·  {0:N1} × {1:N1} × {2:N1}", i.Max[0] - i.Min[0], i.Max[1] - i.Min[1], i.Max[2] - i.Min[2]);
            if (i.Estado == Info.Cargando)
                texto += string.Format(c, "  ·  {0} {1:0} %", Textos.Cargando, Math.Floor(i.Progreso * 100));
            else if (i.Guardados < i.Total)
                texto += string.Format(c, "  ·  {0} {1:N1} M", Textos.Muestra, i.Guardados / 1e6);
            if (i.Estado == Info.Fallida)
                texto += "\n" + _lienzo.Error;
            _datos.Text = texto;
        }

        public void Cerrar()
        {
            _lienzo.Cerrar();
        }

        protected override void OnPreviewMouseDown(MouseButtonEventArgs e)
        {
            base.OnPreviewMouseDown(e);
            Focus();
        }

        protected override void OnPreviewKeyDown(KeyEventArgs e)
        {
            base.OnPreviewKeyDown(e);
            e.Handled = true;
            switch (e.Key)
            {
                case Key.Add:
                case Key.OemPlus: _lienzo.ZoomCentrado(1.25); break;
                case Key.Subtract:
                case Key.OemMinus: _lienzo.ZoomCentrado(0.8); break;
                case Key.D0:
                case Key.NumPad0:
                case Key.Home: _lienzo.Ajustar(); break;
                default: e.Handled = false; break;
            }
        }
    }
}
