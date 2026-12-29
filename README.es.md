# QuickLook.Plugin.NubeFluida

[English](README.md)

Visor de nubes de puntos LAS, LAZ y E57 para [QuickLook](https://github.com/QL-Win/QuickLook). Solo Windows x64.

**Instalar:** descargar `QuickLook.Plugin.NubeFluida.qlplugin` de [Releases](https://github.com/elderbaez/QuickLook.Plugin.NubeFluida/releases), seleccionarlo
en el Explorador, pulsar espacio, **Instalar** y reiniciar QuickLook.

- Arrastrar: girar (Mayús + arrastrar mueve). Rueda: ampliar. Doble clic, `0` o Inicio: ajustar.
- Las nubes grandes se reducen a 5 millones de puntos como mucho: es una vista previa, no sirve para medir.
- Un LAZ se ve rayado hasta que termina de cargar; no muestra las fotos de un E57.

Compilar con `compilar.ps1`; antes hay que ajustar las rutas de `nativo/.cargo/config.toml`. Licencia MIT.
