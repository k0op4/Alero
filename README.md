<div align="center">

<img src="branding/alero_icon.svg" width="96" alt="Alero">

# Alero

### Tu teléfono y tu PC, conectados.

Tu teléfono Android y tu PC con Windows o Linux, conectados por tu red local o por cable USB.<br>
Sin cuenta, sin nube y sin servidores.

<a href="https://github.com/k0op4/Alero/releases/latest"><img src="https://img.shields.io/badge/Descargar%20Alero-8B5CF6?style=for-the-badge&logo=github&logoColor=white" alt="Descargar Alero"></a>
<a href="README.en.md">Read in English</a>

<img src="https://img.shields.io/badge/Android-8.0%2B-3DDC84?logo=android&logoColor=black" alt="Android 8.0+">
<img src="https://img.shields.io/badge/Windows-x64-0078D4?logo=windows&logoColor=white" alt="Windows x64">
<img src="https://img.shields.io/badge/Linux-x64-FCC624?logo=linux&logoColor=black" alt="Linux x64">
<img src="https://img.shields.io/badge/license-GPL--3.0--or--later-blue" alt="GPL-3.0-or-later">

<p align="center">
<img src="fastlane/metadata/android/es-ES/images/phoneScreenshots/1.png" width="18%" alt="Inicio">
<img src="fastlane/metadata/android/es-ES/images/phoneScreenshots/2.png" width="18%" alt="Archivos del ordenador">
<img src="fastlane/metadata/android/es-ES/images/phoneScreenshots/3.png" width="18%" alt="Alero Vault">
<img src="fastlane/metadata/android/es-ES/images/phoneScreenshots/4.png" width="18%" alt="Tema claro">
<img src="fastlane/metadata/android/es-ES/images/phoneScreenshots/5.png" width="18%" alt="Dispositivos">
</p>

[Funciones](#funciones-principales) · [Island](#alero-island) · [Descargas](#descargas)

</div>

## Funciones principales

| Desde la computadora | Desde el teléfono |
| --- | --- |
| Enviar archivos y carpetas, con transferencias reanudables | Enviar archivos y compartir desde cualquier app |
| Explorar, renombrar y borrar los archivos del teléfono | Explorar las carpetas que comparte la computadora |
| Notificaciones con respuesta, SMS y llamadas | Touchpad, teclado y teclas multimedia para la computadora |
| Pantalla, cámara, webcam y grabación del teléfono (scrcpy) | La pantalla de la computadora en vivo, con su puntero |
| Controles rápidos: No molestar, linterna, volumen, buscar mi teléfono | |
| Portapapeles compartido | Portapapeles compartido |

## Material 3 Expressive

En Android puedes usar la identidad de Alero o la paleta tonal de Material 3 Expressive, tomada del fondo de pantalla o del color que elijas.

## Alero Island

Una isla en la parte superior de la pantalla de la computadora: música con letras, notificaciones, llamadas, transferencias, controles y estado del equipo.

## Cómo funciona

1. Instala el APK de Android y el instalador de Windows o el paquete de Linux (.deb, .rpm, AppImage o .tar.gz) de la misma versión.
2. Abre Alero en ambos dispositivos, conéctalos a la misma red Wi-Fi y empareja en **Dispositivos**, o escanea el QR de la computadora.
3. Permite el control remoto en Windows y concede al teléfono solo los permisos de las funciones que vayas a usar.

La interfaz está en español e inglés (Ajustes → Apariencia → Idioma; «Sistema» sigue el idioma del dispositivo).

### Controlar la computadora desde el teléfono

El touchpad mueve el puntero con un dedo y desplaza con dos. Toca dos veces y mantén el segundo toque para arrastrar o seleccionar. Los botones izquierdo y derecho quedan activos hasta que los vuelves a tocar. El botón del teclado abre la entrada de texto y los atajos.

### Usar el teléfono desde la computadora

**Acceso remoto** abre la pantalla del teléfono en una ventana con [scrcpy](https://github.com/Genymobile/scrcpy), por depuración USB o inalámbrica, que el dueño del teléfono autoriza en Android. La misma página abre la cámara del teléfono, la convierte en webcam mediante OBS Studio y graba la pantalla en un archivo de video.

### Archivos y privacidad

La sección Música del explorador excluye audios de 5 segundos o menos, tonos de llamada, sonidos de notificación y alarmas. **Todas las carpetas** requiere el permiso especial de almacenamiento compartido de Android. Los datos privados de otras apps siguen inaccesibles. Pulsa una transferencia completada para abrirla con la aplicación asociada del sistema.

El ajuste opcional **Seguridad** de Android desbloquea la app con la huella del sistema o el PIN del dispositivo. Alero nunca guarda el PIN ni datos biométricos.

## Descargas

Los paquetes de Android, Windows y Linux se publican en **[GitHub Releases](https://github.com/k0op4/Alero/releases)** junto con las novedades de cada versión. Consulta también el [historial de cambios](CHANGELOG.md).

Descarga siempre el APK y el instalador de la misma versión.

## Firma y limitaciones

Las compilaciones de Android conservan una sola identidad de firma para que cada versión actualice a la anterior. No es un certificado de producción. Google Play Protect puede bloquear APK descargados de GitHub porque la app declara capacidades sensibles (acceso a notificaciones, SMS), aunque el APK esté bien firmado; consulta la [guía de Play Protect para desarrolladores](https://developers.google.com/android/play-protect/warning-dev-guidance). El instalador de Windows no tiene firma Authenticode comercial.

En Linux (x64), los paquetes incluyen scrcpy y adb. En Wayland, la pantalla del PC en el teléfono se actualiza despacio.

¿Quieres compilar Alero? Consulta la [guía de compilación](docs/BUILD.md).

Licencia [GNU GPL-3.0-or-later](LICENSE).

## Desarrolladores

Un proyecto de **Alero Team**, desarrollado por:

- **[@edwindidier17](https://github.com/edwindidier17)**
- **[@k0op4](https://github.com/k0op4)**

---

<div align="center">
  <sub>Diseñado para Android, Windows y Linux · Alero Team</sub>
</div>