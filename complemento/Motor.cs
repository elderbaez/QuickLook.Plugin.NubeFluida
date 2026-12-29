using System;
using System.ComponentModel;
using System.IO;
using System.Reflection;
using System.Runtime.InteropServices;
using System.Threading;

namespace QuickLook.Plugin.NubeFluida
{
    /// <summary>La cámara, tal como la lee el motor.</summary>
    [StructLayout(LayoutKind.Sequential)]
    internal struct Vista
    {
        [MarshalAs(UnmanagedType.ByValArray, SizeConst = 9)] public double[] R;
        [MarshalAs(UnmanagedType.ByValArray, SizeConst = 3)] public double[] Pivote;
        [MarshalAs(UnmanagedType.ByValArray, SizeConst = 3)] public double[] T;
        public double Escala;
        public uint Ortogonal, Ancho, Alto, Tam, Modo, Claro, Maximo;
    }

    [StructLayout(LayoutKind.Sequential)]
    internal struct Info
    {
        public ulong Total, Guardados;
        public double Progreso;
        public uint Estado, Datos, Version;
        [MarshalAs(UnmanagedType.ByValArray, SizeConst = 3)] public double[] Min;
        [MarshalAs(UnmanagedType.ByValArray, SizeConst = 3)] public double[] Max;
        [MarshalAs(UnmanagedType.ByValArray, SizeConst = 3)] public double[] EncMin;
        [MarshalAs(UnmanagedType.ByValArray, SizeConst = 3)] public double[] EncMax;

        public const uint HayColor = 1, HayIntensidad = 2, HayClase = 4;
        public const uint Cargando = 0, Fallida = 2;
    }

    internal static class Nativo
    {
        private const string Dll = "nube_quicklook.dll";

        static Nativo()
        {
            // Se carga por su ruta completa; después DllImport la encuentra por el nombre.
            string carpeta = Path.GetDirectoryName(Assembly.GetExecutingAssembly().Location);
            if (LoadLibrary(Path.Combine(carpeta, Dll)) == IntPtr.Zero)
                throw new Win32Exception();
        }

        [DllImport("kernel32", CharSet = CharSet.Unicode, SetLastError = true)]
        private static extern IntPtr LoadLibrary(string ruta);

        [DllImport(Dll, CharSet = CharSet.Unicode, CallingConvention = CallingConvention.Cdecl)]
        internal static extern IntPtr nube_abrir(string ruta, UIntPtr nr, [Out] char[] error, UIntPtr cabe, out uint ne);

        [DllImport(Dll, CallingConvention = CallingConvention.Cdecl)]
        internal static extern void nube_cerrar(IntPtr n);

        [DllImport(Dll, CharSet = CharSet.Unicode, CallingConvention = CallingConvention.Cdecl)]
        internal static extern uint nube_info(IntPtr n, out Info info, [Out] char[] error, UIntPtr cabe);

        [DllImport(Dll, CallingConvention = CallingConvention.Cdecl)]
        internal static extern uint nube_pintar(IntPtr n, ref Vista vista, [Out] byte[] destino, [Out] float[] profundidad);
    }

    /// <summary>Una nube abierta. La comparten varios hilos: se cierra cuando la suelta el último.</summary>
    internal sealed class Documento
    {
        private readonly IntPtr _n;
        private int _usos = 1;

        private Documento(IntPtr n)
        {
            _n = n;
        }

        public static Documento Abrir(string ruta)
        {
            var error = new char[400];
            uint ne;
            IntPtr n = Nativo.nube_abrir(ruta, (UIntPtr)(uint)ruta.Length, error, (UIntPtr)(uint)error.Length, out ne);
            if (n == IntPtr.Zero)
                throw new InvalidDataException(new string(error, 0, (int)ne));
            return new Documento(n);
        }

        public static void Hilo(string nombre, ThreadStart tarea)
        {
            new Thread(tarea) { IsBackground = true, Name = "NubeFluida." + nombre }.Start();
        }

        public Documento Tomar()
        {
            Interlocked.Increment(ref _usos);
            return this;
        }

        public void Soltar()
        {
            if (Interlocked.Decrement(ref _usos) == 0)
                Nativo.nube_cerrar(_n);
        }

        public Info Leer(out string error)
        {
            var texto = new char[400];
            Info info;
            uint n = Nativo.nube_info(_n, out info, texto, (UIntPtr)(uint)texto.Length);
            error = new string(texto, 0, (int)n);
            return info;
        }

        public bool Pintar(ref Vista v, byte[] destino, float[] profundidad)
        {
            return Nativo.nube_pintar(_n, ref v, destino, profundidad) != 0;
        }
    }
}
