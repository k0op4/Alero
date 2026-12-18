// English for the Spanish strings of the app. The Spanish text is the key (see l10n.dart): a string that is
// missing here is shown in Spanish. `{}` marks an argument slot (`{0}`, `{1}`… when the English word order differs).
// test/l10n_test.dart checks that both sides have the same slots.

const Map<String, String> kEnglish = {
  'iOS te pedirá permiso para usar la red local: acéptalo.':
      'iOS will ask to use the local network: allow it.',
  'Archivos': 'Files',
  'Fotos y vídeos': 'Photos and videos',
  'Hacer una foto': 'Take a photo',
  'Del carrete, sin dar permisos': 'From your library, no permission needed',
  'Fondo del iPhone en el ordenador': 'iPhone wallpaper on the computer',
  'iOS no deja leer tu fondo de pantalla: elige una foto y el ordenador la dibujará dentro de la imagen de tu iPhone.':
      'iOS does not let apps read your wallpaper: pick a photo and the computer will draw it inside your iPhone\'s picture.',
  'Quitar el fondo': 'Remove wallpaper',
  'Un iPhone no comparte esto': 'An iPhone does not share this',
  'iOS no deja que una app comparta los mensajes, las llamadas, las notificaciones ni los archivos del teléfono con el ordenador. Con el iPhone puedes enviar archivos y usar el portapapeles.':
      'iOS does not let an app share the phone\'s messages, calls, notifications or files with the computer. With the iPhone you can send files and use the clipboard.',
  '{} es un ordenador': '{} is a computer',
  'Elige un teléfono en Inicio para ver sus mensajes, llamadas, notificaciones y archivos.':
      'Pick a phone in Home to see its messages, calls, notifications and files.',
  'Quitar silencio': 'Unmute',
  'Enviar mi portapapeles al otro equipo': 'Send my clipboard to the other computer',
  'Enviar enlace': 'Send link',
  'Enlace copiado': 'Link copied',
  '¿Aún no tienes Alero en el PC?': 'No Alero on your PC yet?',
  'Paso {} de {}': 'Step {} of {}',
  'Instala Alero en tu PC': 'Install Alero on your PC',
  'Alero une tu teléfono con tu ordenador, así que necesita estar en los dos. Es gratis y sin cuentas.':
      'Alero links your phone and your computer, so it has to be on both. It is free and needs no account.',
  'En el PC, abre este enlace:': 'On the PC, open this link:',
  'Descarga el instalador de Windows (.exe) o el paquete de Linux.':
      'Download the Windows installer (.exe) or the Linux package.',
  'Instálalo, ábrelo y vuelve aquí.': 'Install it, open it and come back here.',
  'El teléfono y el PC deben estar en la misma red Wi-Fi.':
      'The phone and the PC must be on the same Wi-Fi network.',
  'Abre Alero en el PC.': 'Open Alero on the PC.',
  'En el PC, entra en Dispositivos: verás un código QR.':
      'On the PC, go to Devices: you will see a QR code.',
  'Pulsa «Escanear código QR» y confirma en el PC.':
      'Tap "Scan QR code" and confirm on the PC.',
  'Ya lo instalé': 'I installed it',
  'Escanear código QR': 'Scan QR code',
  'Emparejar desde la lista': 'Pair from the list',
  'Alero · componentes nativos': 'Alero · native components',
  '999+ elementos': '999+ items',
  '{} elementos': '{} items',
  'Renombrado: {}': 'Renamed: {}',
  'Eliminado: {}': 'Deleted: {}',
  'No se pudo {} {}: {}': 'Couldn\'t {} {}: {}',
  'La carpeta {} está vacía.': 'The folder {} is empty.',
  'Recibiendo {}: {} {}…': 'Receiving {}: {} {}…',
  'No se pudo iniciar: {}': 'Couldn\'t start: {}',
  'otro dispositivo': 'another device',
  'El teléfono está sin conexión.': 'The phone is offline.',
  'Solicitud de emparejamiento': 'Pairing request',
  'Comprueba que {} muestra el código {}': 'Check that {} shows the code {}',
  'El equipo no coincide con el QR. Vuelve a escanearlo.':
      'This device doesn\'t match the QR code. Scan it again.',
  '{} quiere emparejarse. Código {}': '{} wants to pair. Code {}',
  'Emparejado con {}': 'Paired with {}',
  'Emparejamiento cancelado': 'Pairing cancelled',
  'Demasiados intentos de emparejar en poco tiempo. Espera un minuto e inténtalo de nuevo.':
      'Too many pairing attempts in a short time. Wait a minute and try again.',
  'El otro dispositivo no completó la comprobación del código. Actualiza Alero en los dos e inténtalo de nuevo.':
      'The other device didn\'t finish the code check. Update Alero on both devices and try again.',
  'El otro dispositivo no aceptó el emparejamiento':
      'The other device didn\'t accept the pairing',
  'No se pudo emparejar: {}. Comprueba que ambos estén en la misma red.':
      'Couldn\'t pair: {}. Check that both are on the same network.',
  'Archivo entrante': 'Incoming file',
  '{} quiere enviarte {}': '{} wants to send you {}',
  'Cancelado': 'Cancelled',
  'Recibido: {} ({})': 'Received: {} ({})',
  'Enviado: {}': 'Sent: {}',
  'Cancelado: {}': 'Cancelled: {}',
  'Falló {}: {}': '{0} failed: {1}',
  'Descargado: {}': 'Downloaded: {}',
  'No se pudo abrir {}.': 'Couldn\'t open {}.',
  'Archivo recibido': 'File received',
  'Cable USB': 'USB cable',
  'Red local': 'Local network',
  'En el teléfono, toca el aviso de Alero y permite el acceso a «No molestar».':
      'On the phone, tap the Alero notice and allow access to “Do Not Disturb”.',
  'Falta un permiso en el teléfono.': 'A permission is missing on the phone.',
  'El teléfono no pudo hacerlo.': 'The phone couldn\'t do it.',
  'Actívalo en el teléfono: Alero › Ajustes › Llamadas o Mensajes en el ordenador.':
      'Turn it on on the phone: Alero › Settings › Calls or Messages on the computer.',
  'Activa las llamadas en el teléfono: Alero › Ajustes › Llamadas en el ordenador.':
      'Turn on calls on the phone: Alero › Settings › Calls on the computer.',
  'Falta el permiso de llamadas en el teléfono.':
      'The call permission is missing on the phone.',
  'Ese número no es válido.': 'That number isn\'t valid.',
  'Ese ordenador no permite el control remoto. Actívalo en Alero › Ajustes del ordenador.':
      'That computer doesn\'t allow remote control. Turn it on in Alero › Computer settings.',
  'Windows muestra una pantalla protegida (permiso de administrador o bloqueo). Respóndela en el ordenador; el control vuelve solo.':
      'Windows is showing a protected screen (administrator permission or lock). Answer it on the computer; control resumes on its own.',
  'Este ordenador no admite esa función todavía.':
      'This computer doesn\'t support that feature yet.',
  'No se pudo completar la acción en el ordenador.':
      'The action couldn\'t be completed on the computer.',
  '{} detuvo el control desde el teléfono.':
      '{} stopped control from the phone.',
  'Hecho': 'Done',
  'El ordenador no pudo hacerlo': 'The computer couldn\'t do it',
  'La notificación ya no está disponible.':
      'The notification is no longer available.',
  'Portapapeles de {} copiado': 'Clipboard from {} copied',
  'El portapapeles está vacío': 'The clipboard is empty',
  'Portapapeles enviado a {}': 'Clipboard sent to {}',
  'Copiado': 'Copied',
  'Archivo copiado': 'File copied',
  'No se pudo copiar el archivo.': 'Couldn\'t copy the file.',
  'La notificación ya no permite respuestas.':
      'The notification no longer allows replies.',
  'Escribe una respuesta.': 'Write a reply.',
  'La respuesta ocupa {} KB y el máximo que Alero puede llevar al teléfono en un mensaje es {} KB. No se ha enviado ni recortado.':
      'The reply is {} KB and the most Alero can carry to the phone in one message is {} KB. It was not sent or trimmed.',
  'La notificación caducó o fue descartada.':
      'The notification expired or was dismissed.',
  'Falta acceso a las notificaciones en el teléfono.':
      'Notification access is missing on the phone.',
  'La respuesta no es válida.': 'The reply isn\'t valid.',
  'Android rechazó la respuesta por su tamaño. No se envió; acórtala e inténtalo de nuevo.':
      'Android rejected the reply because of its size. It wasn\'t sent; shorten it and try again.',
  'La app del teléfono no aceptó la respuesta.':
      'The phone app didn\'t accept the reply.',
  'No se pudo abrir el archivo.': 'Couldn\'t open the file.',
  'No se pudo abrir {}. Comprueba que sigue disponible.':
      'Couldn\'t open {}. Check that it\'s still available.',
  'Android ya no puede preguntar: concede Fotos y vídeos o Música y audio en los permisos de la app.':
      'Android can no longer ask: grant Photos and videos or Music and audio in the app\'s permissions.',
  'Android ya no puede preguntar: concede Teléfono en los permisos de la app.':
      'Android can no longer ask: grant Phone in the app\'s permissions.',
  'Android ya no puede preguntar: concede SMS y Contactos en los permisos de la app.':
      'Android can no longer ask: grant SMS and Contacts in the app\'s permissions.',
  'Fondo enviado al ordenador': 'Wallpaper sent to the computer',
  'Ese QR no es de esta app.': 'That QR code isn\'t from this app.',
  'Buscando el teléfono por el cable…': 'Looking for the phone over the cable…',
  'La carpeta tiene {} archivos; el máximo por envío es 5000.':
      'The folder has {} files; the maximum per send is 5000.',
  'No se pudo enviar: {}': 'Couldn\'t send: {}',
  'se perdió la conexión. Se reintenta sola; comprueba que ambos estén en la misma red Wi-Fi':
      'the connection was lost. It retries by itself; check that both are on the same Wi-Fi network',
  'el archivo llegó dañado. Vuelve a enviarlo':
      'the file arrived damaged. Send it again',
  'el otro dispositivo no lo aceptó': 'the other device didn\'t accept it',
  'versiones incompatibles. Actualiza la app en ambos dispositivos':
      'incompatible versions. Update the app on both devices',
  'el nombre del archivo no es válido': 'the file name isn\'t valid',
  'No se pudo iniciar Alero: {}': 'Couldn\'t start Alero: {}',
  'No se pudo cifrar el archivo.': 'Couldn\'t encrypt the file.',
  'No se pudo abrir el archivo cifrado.': 'Couldn\'t open the encrypted file.',
  'No se pudo leer el archivo seleccionado.':
      'Couldn\'t read the selected file.',
  'Por seguridad, Alero no ejecuta programas: te lo muestra en su carpeta.':
      'For security, Alero doesn\'t run programs: it shows it in its folder.',
  'No se pudo abrir': 'Couldn\'t open',
  'Ordenador': 'Computer',
  'Enviar': 'Send',
  'Compartir carpeta': 'Share folder',
  'OBS WebSocket 5 no está disponible.': 'OBS WebSocket 5 isn\'t available.',
  'Introduce la contraseña de OBS WebSocket.':
      'Enter the OBS WebSocket password.',
  'OBS rechazó la conexión o su contraseña.':
      'OBS rejected the connection or its password.',
  'OBS rechazó {}: {}': 'OBS rejected {}: {}',
  'La webcam con OBS solo está disponible en Windows por ahora.':
      'The OBS webcam is only available on Windows for now.',
  'OBS cerró la conexión.': 'OBS closed the connection.',
  'El ordenador no respondió. Comprueba que Alero esté conectado.':
      'The computer didn\'t respond. Check that Alero is connected.',
  'Archivo actualizado en Windows.': 'File updated on Windows.',
  'Windows no pudo realizar el cambio solicitado.':
      'Windows couldn\'t make the requested change.',
  'Windows no ha autorizado ninguna carpeta. Añade una carpeta en Alero para Windows › Ajustes.':
      'Windows hasn\'t authorized any folder. Add a folder in Alero for Windows › Settings.',
  'La carpeta es de solo lectura. Windows debe autorizar cambios en sus ajustes.':
      'The folder is read-only. Windows must authorize changes in its settings.',
  'Ruta rechazada por motivos de seguridad.':
      'Path rejected for security reasons.',
  'El ordenador rechazó el acceso a este archivo.':
      'The computer denied access to this file.',
  'La cámara está ocupada o el teléfono la bloqueó. Cierra otras apps de cámara, desbloquea el teléfono y vuelve a intentarlo.':
      'The camera is busy or the phone has locked it. Close other camera apps, unlock the phone and try again.',
  'La cámara en una ventana necesita Android 12 o posterior.':
      'The camera in a window needs Android 12 or later.',
  'Acepta la depuración USB en el teléfono.':
      'Accept USB debugging on the phone.',
  'El teléfono ya no está conectado por ADB.':
      'The phone is no longer connected over ADB.',
  'La ventana del teléfono se cerró por un error.':
      'The phone window closed because of an error.',
  'en pausa': 'paused',
  'Buena': 'Good',
  'Mala': 'Poor',
  'Deficiente': 'Weak',
  'Batería mantenida': 'Battery maintained',
  'Datos móviles': 'Mobile data',
  '2,4 GHz': '2.4 GHz',
  'señal buena': 'good signal',
  'señal media': 'fair signal',
  'señal débil': 'weak signal',
  'Sin conexión; reintento en {} s ({} de {})':
      'Offline; retrying in {} s ({} of {})',
  'No se puede conectar; comprueba que el otro dispositivo tenga la app abierta':
      'Can\'t connect; check that the other device has the app open',
  'No se puede leer el archivo': 'Can\'t read the file',
  'Dirección no válida': 'Invalid address',
  'Se perdió la conexión': 'Connection lost',
  'Pulsa Conectar para volver a usarlo': 'Press Connect to use it again',
  'Se volverá a conectar cuando lo conecten desde allí':
      'It will reconnect when it is connected from there',
  'Ese dispositivo está desconectado; conéctalo primero':
      'That device is disconnected; connect it first',
  'El otro dispositivo ya no confía en este':
      'The other device no longer trusts this one',
  'Ese dispositivo no está emparejado': 'That device isn\'t paired',
  'Ese dispositivo no está en la red ahora':
      'That device isn\'t on the network right now',
  'Esta transferencia no se puede reintentar':
      'This transfer can\'t be retried',
  'Nombre de archivo no permitido': 'File name not allowed',
  'El archivo llegó dañado': 'The file arrived damaged',
  'El contenido es demasiado grande': 'The content is too large',
  'No se conoce la dirección del otro dispositivo':
      'The other device\'s address isn\'t known',
  'No se pudo vincular ADB. Comprueba la IP, el puerto y el código temporal.':
      'Couldn\'t pair ADB. Check the IP, the port and the temporary code.',
  'Dispositivo vinculado correctamente con Android.':
      'Device paired with Android.',
  'adb no está en marcha.': 'adb is not running.',
  'Falta adb: instala los paquetes adb y scrcpy de tu distribución.':
      'adb is missing: install your distribution\'s adb and scrcpy packages.',
  'Falta adb: vuelve a compilar con tools\\fetch-scrcpy.ps1.':
      'adb is missing: rebuild with tools\\fetch-scrcpy.ps1.',
  'No veo ningún teléfono por USB. Conéctalo, activa «Depuración USB» y acepta la autorización en su pantalla.':
      'I can\'t see any phone over USB. Connect it, turn on “USB debugging” and accept the authorization on its screen.',
  'Hay más de un dispositivo USB conectado. Deja solo el teléfono.':
      'More than one USB device is connected. Leave only the phone.',
  'adb no pudo abrir el túnel: {}': 'adb couldn\'t open the tunnel: {}',
  'Android no entregó la captura.': 'Android didn\'t deliver the capture.',
  'Pantalla principal': 'Main display',
  'respuesta inesperada de adb': 'unexpected adb response',
  'sin respuesta': 'no response',
  'Los grupos necesitan MMS: solo la app de mensajes del teléfono puede enviarlos.':
      'Groups need MMS: only the phone\'s messaging app can send them.',
  'Falta el permiso para enviar SMS en el teléfono.':
      'The permission to send SMS is missing on the phone.',
  'La conversación ya no existe en el teléfono.':
      'The conversation no longer exists on the phone.',
  'El mensaje está vacío.': 'The message is empty.',
  'El teléfono no pudo enviar el SMS.': 'The phone couldn\'t send the SMS.',
  'Formato de bóveda no admitido': 'Unsupported vault format',
  'Sin nombre': 'Unnamed',
  'La clave necesita al menos 4 caracteres.':
      'The passphrase needs at least 4 characters.',
  'Alero Vault solo admite Android y Windows.':
      'Alero Vault only supports Android and Windows.',
  'No se pudo proteger o abrir el contenido de la bóveda.':
      'Couldn\'t protect or open the vault\'s contents.',
  'Registro cifrado inválido': 'Invalid encrypted record',
  'ID inválido': 'Invalid ID',
  'Nombre inválido': 'Invalid name',
  'Archivo demasiado grande (máximo 8 MB).': 'File too large (8 MB maximum).',
  'adb no está instalado en este ordenador (en Debian: sudo apt install adb).':
      'adb is not installed on this computer (on Debian: sudo apt install adb).',
  'Autoriza la depuración USB desde la pantalla del teléfono.':
      'Authorize USB debugging from the phone\'s screen.',
  'No se detecta ningún teléfono USB autorizado. Revisa el cable y la depuración USB.':
      'No authorized USB phone detected. Check the cable and USB debugging.',
  'Selecciona el teléfono USB': 'Select the USB phone',
  'Cancelar': 'Cancel',
  'Depuración USB autorizada: {}.': 'USB debugging authorized: {}.',
  'No se pudo consultar adb por USB.': 'Couldn\'t query adb over USB.',
  'ADB inalámbrico conectado y autorizado: {}':
      'Wireless ADB connected and authorized: {}',
  'ADB inalámbrico desconectado. El emparejamiento Alero se conserva.':
      'Wireless ADB disconnected. The Alero pairing is kept.',
  'No se pudo desconectar el transporte ADB.':
      'Couldn\'t disconnect the ADB transport.',
  'Depuración del teléfono': 'Phone debugging',
  'Depuración USB': 'USB debugging',
  'Depuración inalámbrica': 'Wireless debugging',
  'Desconectar ADB Wi-Fi': 'Disconnect Wi-Fi ADB',
  'USB requiere autorización del teléfono. Para Wi-Fi, activa Depuración inalámbrica en Android y utiliza su IP, puerto y código de vinculación. Marca «Permitir siempre en esta red» en el teléfono: así Alero se reconecta solo cuando vuelve el Wi-Fi.':
      'USB needs the phone\'s authorization. For Wi-Fi, turn on Wireless debugging on Android and use its IP, port and pairing code. Check “Always allow on this network” on the phone so Alero reconnects by itself when Wi-Fi returns.',
  'Transporte ADB elegido: {}': 'ADB transport chosen: {}',
  'Vinculado, pero no se pudo conectar. Pulsa «Conectar» en la pestaña Código con el puerto de Depuración inalámbrica.':
      'Paired, but couldn\'t connect. Press “Connect” in the Code tab with the Wireless debugging port.',
  'No fue posible vincular por QR. Prueba con el código de vinculación.':
      'Pairing by QR wasn\'t possible. Try the pairing code.',
  'Introduce una dirección IPv4 válida del teléfono.':
      'Enter a valid IPv4 address for the phone.',
  'Introduce el puerto de vinculación y el código temporal de seis dígitos de Android.':
      'Enter the pairing port and Android\'s six-digit temporary code.',
  'El puerto de conexión ADB debe estar entre 1 y 65535.':
      'The ADB connection port must be between 1 and 65535.',
  'No se encontró el puerto ADB por mDNS. Introduce el puerto de conexión que aparece en Depuración inalámbrica (distinto del de vinculación).':
      'The ADB port wasn\'t found via mDNS. Enter the connection port shown in Wireless debugging (different from the pairing port).',
  'Android no autorizó la conexión ADB. Revisa la IP, el puerto y el emparejamiento.':
      'Android didn\'t authorize the ADB connection. Check the IP, the port and the pairing.',
  'No fue posible establecer ADB por Wi-Fi. Comprueba que los dispositivos estén en la misma red y el teléfono autorice la depuración inalámbrica.':
      'Couldn\'t establish ADB over Wi-Fi. Check that the devices are on the same network and the phone authorizes wireless debugging.',
  'Código QR': 'QR code',
  'Código': 'Code',
  'En el teléfono abre Ajustes › Opciones de desarrollador › Depuración inalámbrica y toca «Vincular dispositivo con código QR». Escanea este código: el resto se completa solo.':
      'On the phone, open Settings › Developer options › Wireless debugging and tap “Pair device with QR code”. Scan this code: the rest completes by itself.',
  'Código QR de vinculación ADB': 'ADB pairing QR code',
  'Vinculando y conectando…': 'Pairing and connecting…',
  'Esperando al teléfono… Ambos deben estar en la misma red Wi-Fi.':
      'Waiting for the phone… Both must be on the same Wi-Fi network.',
  'En el teléfono abre Ajustes › Opciones de desarrollador › Depuración inalámbrica. Actívala y, si es la primera vez, selecciona «Vincular dispositivo con código de vinculación».':
      'On the phone, open Settings › Developer options › Wireless debugging. Turn it on and, if it\'s the first time, choose “Pair device with pairing code”.',
  'Dirección IP del teléfono (p. ej., 192.168.1.10)':
      'Phone IP address (e.g., 192.168.1.10)',
  'Vincular por primera vez': 'Pair for the first time',
  'Desactívalo si este ordenador ya está autorizado.':
      'Turn it off if this computer is already authorized.',
  'Puerto de vinculación': 'Pairing port',
  'Código temporal de 6 dígitos': '6-digit temporary code',
  'Puerto de conexión ADB (opcional con mDNS)':
      'ADB connection port (optional with mDNS)',
  'No reutilices el puerto de vinculación salvo que Android muestre el mismo.':
      'Don\'t reuse the pairing port unless Android shows the same one.',
  'Conectando…': 'Connecting…',
  'Conectar': 'Connect',
  'Alero está bloqueado': 'Alero is locked',
  'Usa tu huella o el PIN del dispositivo.':
      'Use your fingerprint or the device PIN.',
  'Desbloquear': 'Unlock',
  'Número desconocido': 'Unknown number',
  'Llamada entrante de {}': 'Incoming call from {}',
  'En llamada con {}': 'On a call with {}',
  'Llamada entrante en el teléfono': 'Incoming call on the phone',
  'En llamada': 'On a call',
  'Rechazar': 'Decline',
  'Contestar': 'Answer',
  'Colgar': 'Hang up',
  'Llamar desde el teléfono': 'Call from the phone',
  'Número': 'Number',
  'El teléfono marca y hablas por él o por sus auriculares.':
      'The phone dials and you talk through it or its headset.',
  'Llamar': 'Call',
  'Llamadas': 'Calls',
  'Actualizar': 'Refresh',
  'Activa las llamadas en el teléfono': 'Turn on calls on the phone',
  'En el teléfono: Alero › Ajustes › Llamadas en el ordenador.':
      'On the phone: Alero › Settings › Calls on the computer.',
  'Llamando a {} desde el teléfono…': 'Calling {} from the phone…',
  'Número o nombre': 'Number or name',
  'Borrar': 'Clear',
  'Recientes': 'Recent',
  'Falta el permiso del registro de llamadas':
      'The call log permission is missing',
  'En el teléfono: Alero › Ajustes › Llamadas en el ordenador. Apágalo y vuelve a encenderlo para concederlo.':
      'On the phone: Alero › Settings › Calls on the computer. Turn it off and on again to grant it.',
  'No hay llamadas recientes.': 'No recent calls.',
  'Llamar a {}': 'Call {}',
  'Portapapeles': 'Clipboard',
  'Envía lo que copiaste en este dispositivo, o vuelve a copiar algo del historial.':
      'Send what you copied on this device, or copy something from the history again.',
  'Enviar mi portapapeles': 'Send my clipboard',
  'Historial': 'History',
  'Aún no hay nada reciente.': 'Nothing recent yet.',
  'Copiar': 'Copy',
  'Cable y conexiones': 'Cable and connections',
  'Alero por cable USB': 'Alero over a USB cable',
  'Conecta Alero con el ordenador por el cable, sin Wi-Fi. Se inicia desde el ordenador (Dispositivos › Cable y conexiones › Conectar) y necesita «Depuración USB» activada en este teléfono.':
      'Connect Alero to the computer over the cable, without Wi-Fi. It starts from the computer (Devices › Cable and connections › Connect) and needs “USB debugging” turned on on this phone.',
  'Conecta Alero con el teléfono por el cable, sin Wi-Fi. Activa «Depuración USB» en el teléfono (Opciones de desarrollador) y acepta la autorización que aparece. Archivos, portapapeles, notificaciones y pantalla funcionan igual.':
      'Connect Alero to the phone over the cable, without Wi-Fi. Turn on “USB debugging” on the phone (Developer options) and accept the authorization that appears. Files, clipboard, notifications and screen work the same.',
  'Opciones de desarrollador': 'Developer options',
  'Conectar por cable': 'Connect by cable',
  'Transferir archivos por USB (MTP)': 'Transfer files over USB (MTP)',
  'Para ver el teléfono en el Explorador de Windows y copiar fotos y archivos con el cable. Android te permite elegir el modo USB desde sus ajustes.':
      'To see the phone in Windows Explorer and copy photos and files over the cable. Android lets you choose the USB mode from its settings.',
  'Cómo activarlo': 'How to turn it on',
  'Para copiar archivos con el Explorador de Windows, en el teléfono elige «Transferencia de archivos» al conectar el cable. Encontrarás los pasos en Dispositivos › Cable y conexiones.':
      'To copy files with Windows Explorer, choose “File transfer” on the phone when you plug in the cable. You\'ll find the steps in Devices › Cable and connections.',
  'Transferir archivos por USB': 'Transfer files over USB',
  'Conecta el teléfono al ordenador con un cable de datos (algunos cables solo cargan).':
      'Connect the phone to the computer with a data cable (some cables only charge).',
  'Desbloquea el teléfono.': 'Unlock the phone.',
  'Baja el panel de notificaciones y toca «Carga de este dispositivo mediante USB» (o «USB»).':
      'Pull down the notification panel and tap “Charging this device via USB” (or “USB”).',
  'Elige «Transferencia de archivos».': 'Choose “File transfer”.',
  'En Windows aparece en «Este equipo». Si no, prueba otro puerto o cable.':
      'On Windows it appears under “This PC”. If not, try another port or cable.',
  'Si Android no muestra ese aviso, puedes fijarlo en Opciones de desarrollador › «Configuración USB predeterminada». Alero no puede cambiar el modo USB por ti: Android lo reserva al usuario.':
      'If Android doesn\'t show that notice, you can set it in Developer options › “Default USB configuration”. Alero can\'t change the USB mode for you: Android reserves it for the user.',
  'Cerrar': 'Close',
  'Abrir ajustes USB': 'Open USB settings',
  'Controles del teléfono': 'Phone controls',
  'Elegir y ordenar los controles': 'Choose and arrange controls',
  'Compartir internet desde el teléfono': 'Share internet from the phone',
  'Por cable USB o Wi-Fi: abre sus ajustes en el teléfono': 'Over USB cable or Wi-Fi: opens its settings on the phone',
  'No molestar': 'Do Not Disturb',
  'Linterna': 'Flashlight',
  'Bloquear': 'Lock',
  'Cámara trasera': 'Rear camera',
  'Cámara frontal': 'Front camera',
  'Ver pantalla': 'View screen',
  'Captura': 'Screenshot',
  'Rotación': 'Rotation',
  'Silenciar': 'Mute',
  'Buscar teléfono': 'Find phone',
  'Arrastra para ordenar y apaga los que no uses. Los {} primeros quedan siempre a la vista; el resto, en «Controles avanzados».':
      'Drag to reorder and turn off the ones you don\'t use. The first {} are always visible; the rest go under “Advanced controls”.',
  'Restablecer': 'Reset',
  'Listo': 'Done',
  '¿Apagar el Wi-Fi del teléfono?': 'Turn off the phone\'s Wi-Fi?',
  'Alero está conectado por Wi-Fi: se desconectará hasta que lo vuelvas a encender en el teléfono.':
      'Alero is connected over Wi-Fi: it will disconnect until you turn it back on on the phone.',
  'Apagar': 'Turn off',
  'Cámara {} · {}': 'Camera {} · {}',
  'Captura guardada en la carpeta de descargas: {}':
      'Screenshot saved to the downloads folder: {}',
  'No se pudo capturar la pantalla del teléfono. Desbloquéalo e inténtalo de nuevo.':
      'Couldn\'t capture the phone\'s screen. Unlock it and try again.',
  'Requiere depuración del teléfono': 'Requires phone debugging',
  'Abre la cámara en una ventana (Android 12+)':
      'Opens the camera in a window (Android 12+)',
  'Pide permiso en el teléfono': 'Asks for permission on the phone',
  'Abre Acceso remoto': 'Opens Remote access',
  'La guarda en la carpeta de descargas': 'Saves it to the downloads folder',
  'Lo hace sonar un minuto, aunque esté en silencio':
      'Makes it ring for a minute, even on silent',
  'Envía al teléfono lo que copiaste aquí':
      'Sends the phone what you copied here',
  'Sonido': 'Sound',
  'Vibrar': 'Vibrate',
  'Forma': 'Shape',
  'Siempre': 'Always',
  'Oculta': 'Hidden',
  'Comportamiento': 'Behavior',
  'Una línea fina en el borde. La música, los archivos y el pomodoro solo asoman al pasar el ratón; las llamadas siempre.':
      'A thin line on the edge. Music, files and the pomodoro only peek out under the pointer; calls always do.',
  'Una píldora que flota justo debajo del borde.':
      'A pill floating just below the edge.',
  'Cuelga del borde superior y crece con lo que pasa.':
      'Hangs from the top edge and grows with what happens.',
  'Se aparta cuando hay una ventana debajo y vuelve en el escritorio. Al llevar el ratón al borde aparece siempre.':
      'Steps aside while a window is under it and comes back on the desktop. Moving the pointer to the edge always brings it.',
  'No se ve en reposo: aparece cuando pasa algo o al llevar el ratón al borde.':
      'Not visible at rest: it appears when something happens or the pointer reaches the edge.',
  'La forma en reposo está siempre a la vista.':
      'Its resting shape is always in sight.',
  'Win+A abre la isla': 'Win+A opens the island',
  'En lugar de los ajustes rápidos de Windows. Al apagarlo, Win+A vuelve a ser de Windows.':
      'Instead of Windows\' quick settings. Turn it off and Win+A is Windows\' again.',
  'Controles de este equipo': 'This computer\'s controls',
  'Son los de la pestaña Control, encima del volumen y el brillo. Estado y Agenda (calendario y pomodoro) tienen la suya: cambia de pestaña con la rueda del ratón.':
      'These are the Control tab\'s, above the volume and the brightness. Status and Agenda (calendar and pomodoro) have their own: change tabs with the mouse wheel.',
  'Notificaciones de Windows en la isla':
      'Windows notifications on the island',
  'Junto a las del teléfono, mientras la isla está abierta. Si Windows no da permiso de lectura a Alero, un botón abre su centro de notificaciones.':
      'Next to the phone\'s, while the island is open. If Windows does not let Alero read them, a button opens its notification center.',
  'Luz nocturna': 'Night light',
  'Ajustes de Windows': 'Windows Settings',
  'Sincronizar': 'Sync',
  'Micrófono': 'Microphone',
  'No se pudieron abrir {} elementos. Siguen cifrados en este dispositivo; no se eliminó ninguno.':
      'Couldn\'t open {} items. They remain encrypted on this device; none was deleted.',
  'No se guardaron (siguen donde estaban): {}.':
      'Not saved (still where they were): {}.',
  'Guardados, pero el original SIGUE en el dispositivo; bórralo tú: {}.':
      'Saved, but the original is STILL on the device; delete it yourself: {}.',
  'Mover a la bóveda':
      'Move to the vault',
  'Mover {} archivos a la bóveda':
      'Move {} files to the vault',
  'Se cifran, se comprueba que la copia está completa y entonces se borran del teléfono, también de la galería. Desde ese momento la única copia es la de la bóveda: si desinstalas Alero o borras sus datos, se pierde. Las copias de Google Fotos u otra nube no se tocan: bórralas allí.':
      'They are encrypted, the copy is checked to be whole, and then they are erased from the phone, the gallery included. From then on the only copy is the vault\'s: uninstalling Alero or clearing its data loses it. Copies in Google Photos or another cloud are not touched: delete them there.',
  'Se cifran, se comprueba que la copia está completa y entonces se borran de este equipo, sin pasar por la Papelera. Desde ese momento la única copia es la de la bóveda: si olvidas la clave o pierdes tu cuenta de Windows, se pierde. Las copias de OneDrive u otra nube no se tocan: bórralas allí. Máximo 8 MB por archivo.':
      'They are encrypted, the copy is checked to be whole, and then they are erased from this computer, bypassing the Recycle Bin. From then on the only copy is the vault\'s: forgetting the passphrase or losing your Windows account loses it. Copies in OneDrive or another cloud are not touched: delete them there. 8 MB maximum per file.',
  'Mover y borrar':
      'Move and erase',
  'Este vídeo no se puede reproducir aquí. Puedes exportarlo.':
      'This video can\'t be played here. You can export it.',
  'Vídeo cifrado · toca para verlo':
      'Encrypted video · tap to watch',
  'Sonidos': 'Sounds',
  'Sonidos y vibración': 'Sounds and vibration',
  'Sonidos de transferencias': 'Transfer sounds',
  'Suaves, al enviar, al recibir y si algo falla. Siguen el volumen del sistema.':
      'Soft ones, when something is sent, received or fails. They follow the system volume.',
  'Vibración': 'Vibration',
  'Al terminar una transferencia y al tocar los controles de Alero.':
      'When a transfer ends and when you touch Alero\'s controls.',
  'Silencio': 'Silent',
  'Multimedia': 'Media',
  'Tono de llamada': 'Ringtone',
  'Controles avanzados': 'Advanced controls',
  'Anterior': 'Previous',
  'Reproducir o pausar': 'Play or pause',
  'Siguiente': 'Next',
  'Wi-Fi, Bluetooth, bloqueo, rotación, captura y cámara':
      'Wi-Fi, Bluetooth, lock, rotation, screenshot and camera',
  'Arrastra para cambiar el tamaño de {}; toca para terminar':
      'Drag to resize {}; tap to finish',
  'Mantén presionado para cambiar su tamaño': 'Press and hold to resize',
  'Activado': 'On',
  'Desactivado': 'Off',
  'Emparejados': 'Paired',
  'Ninguno todavía': 'None yet',
  'Empareja tu teléfono con el código QR o desde la lista de la red.':
      'Pair your phone with the QR code or from the network list.',
  'En esta red': 'On this network',
  'No hay nada a la vista. Abre Alero en el otro dispositivo, en la misma red Wi-Fi, o conéctalos con un cable.':
      'Nothing in sight. Open Alero on the other device, on the same Wi-Fi network, or connect them with a cable.',
  'Emparejar': 'Pair',
  'En el ordenador abre Dispositivos y escanea el código que aparece.':
      'On the computer, open Devices and scan the code that appears.',
  'Escanear': 'Scan',
  'Código QR para emparejar este equipo': 'QR code to pair this device',
  'Escanéalo con el teléfono': 'Scan it with the phone',
  'En la app del teléfono: Dispositivos › Escanear. Sirve aunque el teléfono no vea este equipo en la lista. Solo tendrás que confirmar aquí.':
      'In the phone app: Devices › Scan. It works even if the phone doesn\'t see this device in the list. You\'ll only need to confirm here.',
  'Dirección IP': 'IP address',
  'Dirección IP del otro dispositivo': 'The other device\'s IP address',
  'Está en Ajustes del otro dispositivo.':
      'It\'s in the other device\'s Settings.',
  'Dispositivos': 'Devices',
  'Enviar archivos a {}': 'Send files to {}',
  'Emparejar de nuevo': 'Pair again',
  'Desconectar': 'Disconnect',
  'Olvidar {}': 'Forget {}',
  '¿Olvidar {}?': 'Forget {}?',
  'Se borra el emparejamiento. Para volver a usarlo tendréis que emparejaros otra vez con el código QR. Si solo quieres dejar de usarlo por ahora, pulsa Desconectar.':
      'The pairing is deleted. To use it again you\'ll have to pair once more with the QR code. If you just want to stop using it for now, press Disconnect.',
  'Olvidar': 'Forget',
  '¿Eliminar {} elementos?': 'Delete {} items?',
  '¿Eliminar «{}»?': 'Delete “{}”?',
  '{} del teléfono. No se puede deshacer.':
      '{} from the phone. This can\'t be undone.',
  'Eliminar': 'Delete',
  'Renombrar': 'Rename',
  'Nombre nuevo': 'New name',
  'Abrir': 'Open',
  'Abrir en el ordenador': 'Open on the computer',
  'Descargar carpeta': 'Download folder',
  'Vista previa': 'Preview',
  'Seleccionar todo': 'Select all',
  'Deseleccionar todo': 'Deselect all',
  'Vista previa de {}': 'Preview of {}',
  'Descargar': 'Download',
  'Explorador': 'Explorer',
  'Archivos de {}': 'Files on {}',
  'Conecta un teléfono': 'Connect a phone',
  'Abre Alero en el teléfono emparejado (por Wi-Fi o con el cable) y aquí aparecerán sus archivos.':
      'Open Alero on the paired phone (over Wi-Fi or with the cable) and its files will appear here.',
  'Transferencias en curso': 'Transfers in progress',
  'Pidiendo {} al teléfono…': 'Requesting {} from the phone…',
  'Descargar ({})': 'Download ({})',
  'Eliminar ({})': 'Delete ({})',
  'Subir': 'Upload',
  'Subir carpeta': 'Upload folder',
  'Ordenar': 'Sort',
  'Por nombre': 'By name',
  'Por fecha': 'By date',
  'Por tamaño': 'By size',
  'Ver como lista': 'View as list',
  'Ver como cuadrícula': 'View as grid',
  'El teléfono no lo permite todavía': 'The phone doesn\'t allow it yet',
  'Le avisamos con una notificación. En el teléfono: Alero › Ajustes › Archivos para el ordenador, y activa «Dejar que el ordenador explore mis archivos».':
      'We\'ve notified it. On the phone: Alero › Settings › Files for the computer, and turn on “Let the computer browse my files”.',
  'Falta un permiso en el teléfono': 'A permission is missing on the phone',
  'Android pide permiso para ver fotos, vídeos y música. Concédelo en Alero › Ajustes › Permisos.':
      'Android asks for permission to see photos, videos and music. Grant it in Alero › Settings › Permissions.',
  'El teléfono no responde': 'The phone isn\'t responding',
  'Comprueba que Alero está abierto y conectado, y vuelve a intentarlo.':
      'Check that Alero is open and connected, and try again.',
  'Volver a intentarlo': 'Try again',
  'Ubicaciones': 'Locations',
  'Subir un nivel': 'Up one level',
  'Audio de más de 5 segundos · sin tonos, alarmas ni notificaciones':
      'Audio longer than 5 seconds · no ringtones, alarms or notifications',
  'No se pudo leer esta carpeta.': 'Couldn\'t read this folder.',
  'Esta carpeta está vacía.': 'This folder is empty.',
  '{} elementos{}': '{} items{}',
  'En el teléfono: Ajustes › Archivos para el ordenador › Todas las carpetas › Permitir':
      'On the phone: Settings › Files for the computer › All folders › Allow',
  'Falta el permiso de Android para ver {}':
      'Android permission to view {} is missing',
  'Miniatura de {}': 'Thumbnail of {}',
  'Carpeta': 'Folder',
  'Más opciones': 'More options',
  'Fotos': 'Photos',
  'Vídeos': 'Videos',
  'El teléfono aún no comparte sus fotos':
      'The phone isn\'t sharing its photos yet',
  'En el teléfono: Alero › Ajustes › Archivos para el ordenador, y concede «Fotos y vídeos».':
      'On the phone: Alero › Settings › Files for the computer, and grant “Photos and videos”.',
  'No hay nada aquí.': 'Nothing here.',
  'Tapa trasera de {}': 'Back cover of {}',
  'Imagen: {}': 'Image: {}',
  'Dispositivo': 'Device',
  'Control remoto': 'Remote control',
  'Reproductor': 'Player',
  'Controles rápidos': 'Quick controls',
  'Notificaciones': 'Notifications',
  'Actividad reciente': 'Recent activity',
  'Inicio': 'Home',
  'Personalizar': 'Customize',
  'No hay música en reproducción.': 'No music is playing.',
  'Conecta el teléfono para usar sus controles.':
      'Connect the phone to use its controls.',
  'Sin notificaciones.': 'No notifications.',
  'Personalizar inicio': 'Customize Home',
  'Mosaicos': 'Tiles',
  'Arrastra para ordenar y apaga los que no uses. En una ventana ancha, los primeros van a la columna izquierda y el resto a la derecha.':
      'Drag to reorder and turn off the ones you don\'t use. In a wide window, the first ones go in the left column and the rest on the right.',
  'Tamaño de los mosaicos': 'Tile size',
  'Cambia el tamaño del texto, los iconos y los espacios. En pantallas estrechas se ajusta solo.':
      'Changes the size of text, icons and spacing. On narrow screens it adjusts by itself.',
  'Tema y apariencia': 'Theme and appearance',
  'Bienvenido a Alero': 'Welcome to Alero',
  'Abre Alero en el otro dispositivo, en la misma red Wi-Fi o con un cable USB, y empareja los dos.':
      'Open Alero on the other device, on the same Wi-Fi network or with a USB cable, and pair the two.',
  'Emparejar un dispositivo': 'Pair a device',
  'Enviar archivos': 'Send files',
  'Acceso remoto': 'Remote access',
  'Ver {} en Dispositivos': 'View {} in Devices',
  'Conexión cifrada': 'Encrypted connection',
  'Comprueba que ambos dispositivos estén conectados a la misma red.':
      'Check that both devices are connected to the same network.',
  'Conectividad': 'Connectivity',
  'Sin conexión': 'Offline',
  'Almacenamiento': 'Storage',
  '{} de {}': '{} of {}',
  'Batería': 'Battery',
  'Todo': 'All',
  'Enviados': 'Sent',
  'Recibidos': 'Received',
  'Todavía no hay archivos en esta categoría.':
      'No files in this category yet.',
  'Ver menos': 'Show less',
  'Ver más': 'Show more',
  'Abrir carpeta de descargas': 'Open downloads folder',
  'Ver tus notificaciones y tu música en el ordenador':
      'See your notifications and music on the computer',
  'Android pide «Acceso a notificaciones» para leerlas y controlar lo que suena.':
      'Android asks for “Notification access” to read them and control what\'s playing.',
  'Activar': 'Turn on',
  'Bajar volumen': 'Volume down',
  'Subir volumen': 'Volume up',
  'No se está reproduciendo música.': 'No music is playing.',
  'Sin título': 'Untitled',
  'Pausar': 'Pause',
  'Reproducir': 'Play',
  'Abre la app en el teléfono y pulsa «Activar» en el aviso de acceso a notificaciones.':
      'Open the app on the phone and tap “Turn on” in the notification access notice.',
  'No suena nada': 'Nothing is playing',
  'Reproduce música o un vídeo en el ordenador.':
      'Play music or a video on the computer.',
  'Reproduce música o un vídeo en el teléfono y aparecerá aquí.':
      'Play music or a video on the phone and it will appear here.',
  'En {}': 'On {}',
  'Transmitiendo desde {}': 'Playing from {}',
  'Volumen {} de {}': 'Volume {} of {}',
  'Reproduciendo': 'Playing',
  'Sincronizar reproducción': 'Sync playback',
  'Portada': 'Cover art',
  'Mensajes': 'Messages',
  'Aquí verás sus SMS, MMS y los chats de sus apps de mensajería.':
      'Here you\'ll see its SMS, MMS and the chats from its messaging apps.',
  'El teléfono está sin conexión. Alero se reconecta solo.':
      'The phone is offline. Alero reconnects by itself.',
  'Para ver los SMS, en el teléfono: Alero › Ajustes › Mensajes en el ordenador.':
      'To see SMS, on the phone: Alero › Settings › Messages on the computer.',
  'Falta el permiso de SMS en el teléfono (Alero › Ajustes).':
      'The SMS permission is missing on the phone (Alero › Settings).',
  'El teléfono no responde.': 'The phone isn\'t responding.',
  'El teléfono no comparte sus SMS ahora mismo.':
      'The phone isn\'t sharing its SMS right now.',
  'Buscar conversaciones': 'Search conversations',
  'No hay conversaciones.': 'No conversations.',
  'Nada coincide con la búsqueda.': 'Nothing matches the search.',
  'Elige una conversación': 'Choose a conversation',
  'Los SMS y MMS vienen del teléfono; los chats de apps, de sus notificaciones.':
      'SMS and MMS come from the phone; app chats come from its notifications.',
  'Los grupos se responden en el teléfono: Android solo deja enviar MMS a la app de mensajes predeterminada.':
      'Groups are answered on the phone: Android only lets the default messaging app send MMS.',
  'La notificación ya no permite responder. Puedes seguir leyendo lo disponible.':
      'The notification no longer allows replies. You can keep reading what\'s available.',
  'Enviando…': 'Sending…',
  'Android entregó la respuesta a {}.': 'Android delivered the reply to {}.',
  'Sin confirmación del teléfono. Comprueba la conversación antes de repetir.':
      'No confirmation from the phone. Check the conversation before repeating.',
  'No se pudo enviar.': 'Couldn\'t send.',
  '{} · solo los últimos mensajes de la notificación':
      '{} · only the latest messages from the notification',
  'Responder en {}': 'Reply in {}',
  '{} (en el teléfono)': '{} (on the phone)',
  'hace {} min': '{} min ago',
  'hace {} h': '{} h ago',
  'hace {} d': '{} d ago',
  'Conecta tu teléfono para ver las notificaciones.':
      'Connect your phone to see notifications.',
  'Notificaciones de {}': 'Notifications from {}',
  'Borrar todas': 'Clear all',
  'No hay notificaciones recientes.': 'No recent notifications.',
  'Se concede en los ajustes de Android y puedes retirarlo cuando quieras.':
      'It is granted in Android settings and you can revoke it whenever you like.',
  'Todo al día: no hay notificaciones en el teléfono.':
      'All caught up: there are no notifications on the phone.',
  'Notificaciones · {}': 'Notifications · {}',
  'Borrar todo': 'Clear all',
  'No hay notificaciones.': 'No notifications.',
  'Respuesta enviada{}': 'Reply sent{}',
  'Sin confirmación del teléfono. Revisa el chat antes de repetir.':
      'No confirmation from the phone. Check the chat before repeating.',
  'No se pudo enviar la respuesta.': 'Couldn\'t send the reply.',
  '{} mensajes': '{} messages',
  'Silenciar {} en el ordenador': 'Mute {} on the computer',
  'Descartar': 'Dismiss',
  'Responder': 'Reply',
  'Marcar como leído': 'Mark as read',
  'Enviar respuesta': 'Send reply',
  'Este ordenador no permite controlar el mouse ni el teclado.':
      'This computer doesn\'t allow controlling the mouse or the keyboard.',
  'Volumen y reproducción': 'Volume and playback',
  'Control del mouse': 'Mouse control',
  'Un panel táctil para {}.': 'A touchpad for {}.',
  'Conexión': 'Connection',
  'Conectado · {}': 'Connected · {}',
  'Modelo': 'Model',
  'Pantalla': 'Display',
  'Sistema': 'System',
  'Energía': 'Power',
  'Sin batería (sobremesa)': 'No battery (desktop)',
  'Pidiendo la captura a {}…': 'Requesting the screenshot from {}…',
  'Capturar pantalla': 'Take screenshot',
  'Renombrar archivo de Windows': 'Rename Windows file',
  'Nuevo nombre': 'New name',
  'Eliminar archivo del ordenador': 'Delete file from the computer',
  'Esta acción elimina permanentemente «{}» del ordenador. No se envía a la papelera. ¿Continuar?':
      'This permanently deletes “{}” from the computer. It is not sent to the trash. Continue?',
  'Se solicitó el archivo al ordenador.':
      'The file was requested from the computer.',
  'Opciones de archivo': 'File options',
  'Eliminar permanentemente': 'Delete permanently',
  'Acceso por red local a las carpetas autorizadas en Alero para Windows. Solo los dispositivos emparejados pueden abrirlas. Para añadir o quitar carpetas, utiliza Ajustes en el ordenador.':
      'Local-network access to the folders authorized in Alero for Windows. Only paired devices can open them. To add or remove folders, use Settings on the computer.',
  'Volver': 'Back',
  'Carpeta compartida': 'Shared folder',
  'Carpeta vacía': 'Empty folder',
  '{} de {} elementos': '{} of {} items',
  'No hay carpetas compartidas por el ordenador.':
      'The computer isn\'t sharing any folders.',
  'Carpeta aprobada en Windows': 'Folder approved on Windows',
  'El propietario de Windows ha permitido también renombrar y eliminar archivos.':
      'The Windows owner has also allowed renaming and deleting files.',
  'Pantalla del ordenador {}': 'Screen of computer {}',
  'La pantalla del PC no está disponible': 'The PC\'s screen isn\'t available',
  'El ordenador no está enviando imágenes.':
      'The computer isn\'t sending images.',
  'El panel táctil sigue funcionando.': 'The touchpad still works.',
  'Reintentar': 'Retry',
  'Calidad de la pantalla': 'Screen quality',
  'Fluida': 'Smooth',
  'Equilibrada': 'Balanced',
  'Nítida': 'Sharp',
  'Girar la pantalla': 'Rotate the screen',
  'El ordenador todavía no ha enviado una imagen.':
      'The computer hasn\'t sent an image yet.',
  'Conectando con la pantalla…': 'Connecting to the screen…',
  'Captura de {}': 'Screenshot of {}',
  'Captura de pantalla de {}': 'Screenshot of {}',
  'Guardada en {} como {}.': 'Saved in {} as {}.',
  'Abrir carpeta': 'Open folder',
  'Requiere activar el control remoto en el ordenador':
      'Requires turning on remote control on the computer',
  'Archivos del ordenador': 'Computer files',
  'Carpetas que compartiste en el PC': 'Folders you shared on the PC',
  'Control remoto de {}: ratón y teclado':
      'Remote control of {}: mouse and keyboard',
  'Ratón y teclado de {}': 'Mouse and keyboard of {}',
  'Abre Alero en el teléfono emparejado, por Wi-Fi o con el cable.':
      'Open Alero on the paired phone, over Wi-Fi or with the cable.',
  '{} necesita la depuración del teléfono': '{} needs phone debugging',
  'Utiliza «Depuración USB» o «Depuración inalámbrica» en este apartado. Android debe autorizar el ordenador para usar ADB; no hace falta root.':
      'Use “USB debugging” or “Wireless debugging” in this section. Android must authorize the computer to use ADB; root is not needed.',
  'Activar webcam de Windows': 'Turn on Windows webcam',
  'Inicia OBS Studio, activa Herramientas › Servidor WebSocket (puerto 4455) y escribe la contraseña de OBS. Alero utilizará la cámara virtual que Windows muestra en Zoom, Meet y Teams.':
      'Start OBS Studio, turn on Tools › WebSocket Server Settings (port 4455) and enter the OBS password. Alero will use the virtual camera that Windows shows in Zoom, Meet and Teams.',
  'Contraseña de OBS WebSocket': 'OBS WebSocket password',
  'Webcam de Alero activada: selecciona OBS Virtual Camera en tu videollamada.':
      'Alero webcam is on: select OBS Virtual Camera in your video call.',
  'No se pudo iniciar la webcam: {}': 'Couldn\'t start the webcam: {}',
  'Cámara y webcam': 'Camera and webcam',
  'La cámara de Android puede abrirse en una ventana o convertirse en una webcam real de Windows a través de OBS Studio. La webcam aparecerá como dispositivo de vídeo en Zoom, Teams y Meet.':
      'The Android camera can open in a window or become a real Windows webcam through OBS Studio. The webcam will appear as a video device in Zoom, Teams and Meet.',
  'Webcam trasera': 'Rear webcam',
  'Webcam frontal': 'Front webcam',
  'Cerrar cámara': 'Close camera',
  'Grabación': 'Recording',
  'La grabación fue demasiado corta y no se guardó.':
      'The recording was too short and was not saved.',
  'Grabación guardada: {}': 'Recording saved: {}',
  'Grabar pantalla': 'Record screen',
  'Grabando la pantalla del teléfono…': 'Recording the phone\'s screen…',
  'Graba la pantalla del teléfono (con sonido en Android 11 o posterior) en un vídeo .mkv dentro de {}.':
      'Records the phone\'s screen (with sound on Android 11 or later) to an .mkv video in {}.',
  'Detener grabación': 'Stop recording',
  'Grabar': 'Record',
  'Este ordenador no permite controlar el teclado.':
      'This computer doesn\'t allow controlling the keyboard.',
  'Presentación en {}': 'Presentation on {}',
  'Utiliza el teclado remoto de Alero a través de la red local. La presentación debe estar abierta y enfocada en Windows.':
      'Use Alero\'s remote keyboard over the local network. The presentation must be open and in focus on Windows.',
  'Navegador': 'Browser',
  'F5 inicia una presentación de PowerPoint. Las flechas avanzan o retroceden y Esc la termina.':
      'F5 starts a PowerPoint presentation. The arrows move forward or back and Esc ends it.',
  'Inicia el modo Presentar desde Google Slides u otro servicio en la computadora. Las flechas cambian diapositivas y Esc sale del modo presentación.':
      'Start Present mode from Google Slides or another service on the computer. The arrows change slides and Esc exits presentation mode.',
  'Iniciar': 'Start',
  'Salir (Esc)': 'Exit (Esc)',
  'Cronómetro de exposición': 'Presentation timer',
  'Iniciar tiempo': 'Start timer',
  'Los controles envían teclas al programa activo: Alero no puede confirmar qué diapositiva está mostrando Windows. No necesita depuración USB ni inalámbrica.':
      'The controls send keys to the active program: Alero can\'t confirm which slide Windows is showing. It doesn\'t need USB or wireless debugging.',
  'Panel táctil del ordenador': 'Computer touchpad',
  'Un dedo mueve el cursor. Toca para clic. Toca con dos dedos para clic derecho. Dos dedos desplazan. Toca dos veces y mueve sin levantar el segundo toque para seleccionar.':
      'One finger moves the cursor. Tap to click. Tap with two fingers to right-click. Two fingers scroll. Double-tap and move without lifting the second tap to select.',
  'Arrastrando': 'Dragging',
  'Desplazando': 'Scrolling',
  'Desliza para mover el cursor': 'Swipe to move the cursor',
  'Un toque: clic · Dos dedos: clic derecho\nDesliza con dos dedos: desplazar\nDoble toque y mueve: seleccionar':
      'One tap: click · Two fingers: right-click\nSwipe with two fingers: scroll\nDouble-tap and move: select',
  'Clic {}': '{} click',
  'Soltar {}': 'Release {}',
  'Izquierdo': 'Left',
  'Derecho': 'Right',
  'Teclado': 'Keyboard',
  'Sensibilidad del cursor': 'Cursor sensitivity',
  'Precisa': 'Precise',
  'Rápida': 'Fast',
  'Sin conexión con el ordenador.': 'No connection to the computer.',
  'Esperando los datos del ordenador…': 'Waiting for data from the computer…',
  'Este ordenador todavía no admite el control remoto (solo Windows por ahora).':
      'This computer doesn\'t support remote control yet (Windows only for now).',
  'El control remoto está apagado en el ordenador. Actívalo allí en Alero › Ajustes › Control remoto.':
      'Remote control is off on the computer. Turn it on there in Alero › Settings › Remote control.',
  'Nada se está reproduciendo': 'Nothing is playing',
  'Teclado del ordenador': 'Computer keyboard',
  'Lo que escribas aquí se escribe en el ordenador, en la ventana activa.':
      'What you type here is typed on the computer, in the active window.',
  'Escribe aquí': 'Type here',
  'Intro': 'Enter',
  'Suprimir': 'Delete',
  'Izquierda': 'Left',
  'Arriba': 'Up',
  'Abajo': 'Down',
  'Derecha': 'Right',
  'Pegar': 'Paste',
  'Deshacer': 'Undo',
  '¿Bloquear {}?': 'Lock {}?',
  'Se bloquea la sesión de Windows. Para volver hay que iniciar sesión en el ordenador.':
      'The Windows session is locked. To come back you have to sign in on the computer.',
  '¿Suspender {}?': 'Sleep {}?',
  'El ordenador se duerme y la conexión se pierde hasta que lo despiertes.':
      'The computer goes to sleep and the connection is lost until you wake it.',
  'Suspender': 'Sleep',
  'Vaciar el campo (no borra nada en el ordenador)':
      'Empty the field (nothing is deleted on the computer)',
  'Ver toda la pantalla': 'Show the whole screen',
  'Acercar (o pellizca la imagen)': 'Zoom in (or pinch the picture)',
  '¿Apagar {}?': 'Shut down {}?',
  'El ordenador se apaga. Guarda lo que tengas abierto en él: para volver a usarlo hay que encenderlo a mano.':
      'The computer shuts down. Save what you have open on it: to use it again you have to turn it on by hand.',
  'No se pudo: {}': 'Failed: {}',
  'No aparece por Wi-Fi. Activa «Depuración inalámbrica» en el teléfono y vincúlalo una vez con los pasos de abajo.':
      'It doesn\'t appear over Wi-Fi. Turn on “Wireless debugging” on the phone and pair it once with the steps below.',
  'Conectado por Wi-Fi.': 'Connected over Wi-Fi.',
  'No se vinculó. El puerto y el código cambian cada vez que abres la pantalla de vinculación.':
      'It wasn\'t paired. The port and code change every time you open the pairing screen.',
  'Elige un teléfono listo.': 'Choose a ready phone.',
  'Pantalla abierta en otra ventana. Usa el ratón y el teclado como si tocaras el teléfono.':
      'Screen open in another window. Use the mouse and keyboard as if you were touching the phone.',
  'Acceso remoto a {}': 'Remote access to {}',
  'Falta el componente de pantalla': 'The screen component is missing',
  'Esta instalación no incluye scrcpy. Reinstala Alero, copia la carpeta «scrcpy» junto al programa o, en Linux, instala los paquetes adb y scrcpy.':
      'This installation doesn\'t include scrcpy. Reinstall Alero, copy the “scrcpy” folder next to the program or, on Linux, install the adb and scrcpy packages.',
  'Buscar de nuevo': 'Search again',
  'No hay teléfonos a la vista. Conecta uno por USB con «Depuración USB» activada, o búscalo por Wi-Fi.':
      'No phones in sight. Connect one over USB with “USB debugging” turned on, or look for it over Wi-Fi.',
  'Buscando por Wi-Fi…': 'Searching over Wi-Fi…',
  'Buscar por Wi-Fi': 'Search over Wi-Fi',
  'Imagen y sonido': 'Picture and sound',
  'Resolución': 'Resolution',
  'Calidad': 'Quality',
  'Ahorro': 'Saver',
  'Alta': 'High',
  'Fotogramas': 'Frame rate',
  'Orientación': 'Orientation',
  'Sonido del teléfono en el ordenador': 'Phone sound on the computer',
  'Abrir a pantalla completa': 'Open full screen',
  'Apagar la pantalla del teléfono mientras tanto (no se ve duplicada)':
      'Turn off the phone\'s screen meanwhile (it isn\'t shown twice)',
  'En la ventana: Alt+F pantalla completa, Alt+R girar, Ctrl+C y Ctrl+V copian y pegan entre los dos.':
      'In the window: Alt+F full screen, Alt+R rotate, Ctrl+C and Ctrl+V copy and paste between the two.',
  'Vinculando…': 'Pairing…',
  'Controlando {}': 'Controlling {}',
  'Conecta el teléfono por USB o depuración inalámbrica':
      'Connect the phone over USB or wireless debugging',
  '{} listo': '{} ready',
  'Detener': 'Stop',
  'Abriendo…': 'Opening…',
  'Abrir pantalla': 'Open screen',
  'Listo · Wi-Fi': 'Ready · Wi-Fi',
  'Listo · USB': 'Ready · USB',
  'Falta permiso: en el teléfono toca «Permitir» en «¿Permitir la depuración USB?»':
      'Permission missing: on the phone tap “Allow” on “Allow USB debugging?”',
  'Sin respuesta: desconecta y vuelve a conectar el cable':
      'No response: unplug and plug the cable back in',
  'Atrás': 'Back',
  'Preparar el teléfono (una sola vez)': 'Set up the phone (one time only)',
  'Ajustes › Información del teléfono › toca 7 veces «Número de compilación».':
      'Settings › About phone › tap “Build number” 7 times.',
  'Por cable: Ajustes › Sistema › Opciones de desarrollador › activa «Depuración USB», conecta el cable y toca «Permitir» en el teléfono.':
      'By cable: Settings › System › Developer options › turn on “USB debugging”, connect the cable and tap “Allow” on the phone.',
  'Por Wi-Fi: en Opciones de desarrollador activa «Depuración inalámbrica», toca «Vincular dispositivo con código de vinculación» y escribe aquí el puerto y el código.':
      'By Wi-Fi: in Developer options turn on “Wireless debugging”, tap “Pair device with pairing code” and enter the port and the code here.',
  'Puerto': 'Port',
  'Vincular': 'Pair',
  'La depuración da control total del teléfono a los equipos autorizados. Desactívala cuando no la uses.':
      'Debugging gives authorized computers full control of the phone. Turn it off when you are not using it.',
  'Enviar a {}': 'Send to {}',
  'y {} más ({} archivos)': 'and {} more ({} files)',
  'Recibido de {}': 'Received from {}',
  'Enviado a {}': 'Sent to {}',
  'Recibiendo de {}': 'Receiving from {}',
  'Enviando {} archivos': 'Sending {} files',
  'Enviando archivo': 'Sending file',
  'Finalizado': 'Finished',
  '{} de {} finalizados': '{} of {} finished',
  'y {} más': 'and {} more',
  'Preparando…': 'Preparing…',
  'y {} más en curso': 'and {} more in progress',
  'Ocultar': 'Hide',
  'Ver en carpeta': 'Show in folder',
  'Ver en Descargas': 'Show in Downloads',
  'Transferencia terminada': 'Transfer finished',
  'Recibiendo': 'Receiving',
  'Enviando': 'Sending',
  'vídeos': 'videos',
  'música y audio': 'music and audio',
  'Solo compartes las fotos que elegiste. ':
      'You only share the photos you picked. ',
  '{}{}Sin el permiso esas secciones salen vacías.':
      '{}{}Without the permission those sections come out empty.',
  'Nombre de este dispositivo': 'Name of this device',
  'Nombre': 'Name',
  'Así te verán los otros dispositivos.':
      'This is how other devices will see you.',
  'Guardar': 'Save',
  'Autorizar mensajes en el ordenador': 'Allow messages on the computer',
  'Si activas esta función, Alero podrá leer el historial de SMS y MMS del teléfono y los nombres de tus contactos. Un ordenador que hayas emparejado podrá ver esas conversaciones y enviar mensajes SMS usando tu teléfono.\n\nEl contenido se transmite directamente y cifrado entre tus dispositivos, sin subirlo a una nube. La función está desactivada por defecto y puedes desactivarla aquí cuando quieras.\n\nAndroid te pedirá por separado los permisos necesarios para SMS y Contactos.':
      'If you turn this on, Alero will be able to read the phone\'s SMS and MMS history and your contacts\' names. A computer you have paired will be able to see those conversations and send SMS messages using your phone.\n\nThe content is transmitted directly and encrypted between your devices, without uploading it to a cloud. The feature is off by default and you can turn it off here whenever you like.\n\nAndroid will separately ask for the permissions needed for SMS and Contacts.',
  'Entiendo y activar': 'I understand, turn on',
  'Este dispositivo': 'This device',
  'Dirección en la red': 'Network address',
  'Configuración inicial': 'Initial setup',
  'Revisar nombre, permisos y emparejamiento.':
      'Review name, permissions and pairing.',
  'Recepción': 'Receiving',
  'Aceptar archivos sin preguntar': 'Accept files without asking',
  'Solo de dispositivos emparejados.': 'Only from paired devices.',
  'Carpeta de recepción': 'Receiving folder',
  'Seguridad': 'Security',
  'Notas y archivos cifrados en este teléfono.':
      'Encrypted notes and files on this phone.',
  'Bloquear Alero con huella o PIN': 'Lock Alero with fingerprint or PIN',
  'Pide el desbloqueo del sistema al abrir o volver a la app. Las conexiones emparejadas continúan en segundo plano.':
      'Asks for system unlock when opening or returning to the app. Paired connections continue in the background.',
  'Bloquear Alero': 'Lock Alero',
  'No se pudo configurar el bloqueo.': 'Couldn\'t set up the lock.',
  'Permitir que mis teléfonos controlen este equipo':
      'Let my phones control this computer',
  'Mover el ratón, escribir, cambiar el volumen y la música, ver la pantalla y pedir capturas. Solo desde dispositivos emparejados; verás un aviso cuando se use. Bloquear, suspender o apagar siempre se confirman en el teléfono. Apagado por defecto.':
      'Move the mouse, type, change the volume and music, view the screen and request screenshots. Only from paired devices; you will see a notice when it is used. Locking, sleeping or shutting down is always confirmed on the phone. Off by default.',
  'Todavía no está disponible en este sistema. Solo Windows y Linux por ahora.':
      'Not available on this system yet. Windows and Linux only for now.',
  'Compartir carpeta con el teléfono': 'Share a folder with the phone',
  'Solo se permite explorar y descargar archivos de las carpetas que elijas. La conexión debe estar emparejada. No se comparte ninguna carpeta por defecto.':
      'Only browsing and downloading files from the folders you choose is allowed. The connection must be paired. No folder is shared by default.',
  'Añadir': 'Add',
  'Carpeta compartida con teléfonos emparejados':
      'Folder shared with paired phones',
  'Dejar de compartir': 'Stop sharing',
  'Permitir cambios en los archivos compartidos':
      'Allow changes to shared files',
  'Autoriza también renombrar y eliminar archivos desde Android. Desactivado por defecto. No permite eliminar carpetas completas.':
      'Also allows renaming and deleting files from Android. Off by default. It does not allow deleting whole folders.',
  'Editar archivos compartidos': 'Edit shared files',
  'Archivos para el ordenador': 'Files for the computer',
  'Dejar que el ordenador explore mis archivos':
      'Let the computer browse my files',
  'Un ordenador emparejado podrá ver, descargar, renombrar y eliminar tus fotos, vídeos, música y las carpetas que añadas abajo. Las carpetas privadas de otras apps permanecen protegidas. Apagado por defecto.':
      'A paired computer will be able to view, download, rename and delete your photos, videos, music and the folders you add below. Other apps\' private folders stay protected. Off by default.',
  'Explorar archivos desde el ordenador': 'Browse files from the computer',
  'Permisos de fotos, vídeos y música': 'Photo, video and music permissions',
  'Conceder': 'Grant',
  'Carpeta añadida': 'Folder added',
  'Quitar {}': 'Remove {}',
  'Todas las carpetas del dispositivo': 'All folders on the device',
  'Acceso concedido al almacenamiento compartido.':
      'Access granted to shared storage.',
  'Permite explorar el almacenamiento compartido completo. Android mantiene privadas las carpetas de otras apps.':
      'Allows browsing all shared storage. Android keeps other apps\' folders private.',
  'Gestionar': 'Manage',
  'Permitir': 'Allow',
  'Añadir una carpeta': 'Add a folder',
  'Android te deja elegir cuál (por ejemplo Documentos). Solo se comparte esa carpeta.':
      'Android lets you choose which one (for example Documents). Only that folder is shared.',
  'Mensajes en el ordenador': 'Messages on the computer',
  'Leer y enviar SMS desde el ordenador': 'Read and send SMS from the computer',
  'Falta el permiso de SMS de Android. Toca para concederlo.':
      'The Android SMS permission is missing. Tap to grant it.',
  'Un ordenador emparejado verá tus conversaciones SMS y MMS (con los nombres de tus contactos) y podrá enviar SMS. Los mensajes van cifrados y directos, sin nube. Apagado por defecto.':
      'A paired computer will see your SMS and MMS conversations (with your contacts\' names) and will be able to send SMS. Messages travel encrypted and direct, with no cloud. Off by default.',
  'Llamadas en el ordenador': 'Calls on the computer',
  'Contestar, colgar y llamar desde el ordenador':
      'Answer, hang up and call from the computer',
  'Faltan los permisos de llamadas de Android. Toca para concederlos.':
      'The Android call permissions are missing. Tap to grant them.',
  'Un ordenador emparejado verá quién llama y podrá contestar, rechazar, colgar y marcar números. Hablas por el teléfono o sus auriculares. Apagado por defecto.':
      'A paired computer will see who is calling and will be able to answer, decline, hang up and dial numbers. You talk through the phone or its headset. Off by default.',
  'Acerca de y diagnóstico': 'About and diagnostics',
  'Seguridad y permisos': 'Security and permissions',
  'Acceso entre dispositivos': 'Device access',
  'General': 'General',
  'Apariencia': 'Appearance',
  'Claro': 'Light',
  'Oscuro': 'Dark',
  'Modo AMOLED': 'AMOLED mode',
  'Negro puro como fondo del tema oscuro. Ahorra batería en pantallas OLED. Solo se nota cuando el tema oscuro está en uso.':
      'Pure black as the dark theme background. Saves battery on OLED screens. It only shows while the dark theme is in use.',
  'Identidad monocroma de Alero: el mismo aspecto en Windows y Android, con el color reservado al estado (conectado, avisos, errores).':
      'Alero\'s monochrome identity: the same look on Windows and Android, with color reserved for status (connected, notices, errors).',
  'Permisos': 'Permissions',
  'Avisos de la app': 'App notices',
  'Para avisarte de archivos recibidos y solicitudes de emparejamiento.':
      'To notify you of received files and pairing requests.',
  'Acceso a notificaciones': 'Notification access',
  'Permiso especial: muestra tus notificaciones en el ordenador y deja controlar la música desde él.':
      'Special permission: shows your notifications on the computer and lets it control the music.',
  'Silenciada en el ordenador': 'Muted on the computer',
  'Reactivar': 'Unmute',
  'Instalar apps recibidas': 'Install received apps',
  'Permite abrir el instalador al tocar un APK. Cada instalación requiere confirmación de Android.':
      'Lets the installer open when you tap an APK. Each installation requires Android confirmation.',
  'Ver la pantalla desde el ordenador': 'View the screen from the computer',
  'Opcional. Requiere «Depuración USB» o inalámbrica; el ordenador te guía paso a paso.':
      'Optional. Requires “USB debugging” or wireless; the computer guides you step by step.',
  'Acerca de Alero': 'About Alero',
  'Alero {} · Conexión directa entre tus dispositivos.':
      'Alero {} · Direct connection between your devices.',
  'Software libre bajo GNU GPL v3 o posterior.':
      'Free software under GNU GPL v3 or later.',
  'Licencias de código abierto': 'Open source licenses',
  'Diagnóstico': 'Diagnostics',
  'Diagnóstico copiado': 'Diagnostics copied',
  'Ajustes': 'Settings',
  'No se pudo completar. Puedes intentarlo desde Ajustes.':
      'Couldn\'t complete. You can try from Settings.',
  'Concedido': 'Granted',
  'Sin conceder': 'Not granted',
  'Configurar Alero': 'Set up Alero',
  'Omitir': 'Skip',
  'Elige qué compartir': 'Choose what to share',
  'Conecta tus dispositivos': 'Connect your devices',
  'Conecta tu teléfono y tu ordenador por Wi-Fi o USB. Tus archivos viajan directamente entre dispositivos emparejados.':
      'Connect your phone and your computer over Wi-Fi or USB. Your files travel directly between paired devices.',
  'Nombre del dispositivo': 'Device name',
  'Escribe el nombre del equipo': 'Enter the device name',
  'Así aparecerá en el otro equipo.':
      'This is how it will appear on the other device.',
  'Todo es opcional. Android te pedirá confirmar cada permiso; puedes cambiarlo después en Ajustes.':
      'Everything is optional. Android will ask you to confirm each permission; you can change it later in Settings.',
  'Avisos de Alero': 'Alero notices',
  'Para avisarte de transferencias y solicitudes de emparejamiento.':
      'To notify you of transfers and pairing requests.',
  'Permitir avisos': 'Allow notices',
  'Notificaciones del teléfono': 'Phone notifications',
  'Muestra tus notificaciones y permite responder y controlar la música desde el PC.':
      'Shows your notifications and lets you reply and control the music from the PC.',
  'Revisar acceso': 'Review access',
  'Fotos, vídeos y música': 'Photos, videos and music',
  'Un ordenador emparejado podrá explorar y descargar los archivos que autorices.':
      'A paired computer will be able to browse and download the files you authorize.',
  'Elegir archivos compartidos': 'Choose shared files',
  'Todas las carpetas': 'All folders',
  'Comparte el almacenamiento común. Las carpetas privadas de otras apps siguen protegidas.':
      'Shares the common storage. Other apps\' private folders stay protected.',
  'Revisar acceso a carpetas': 'Review folder access',
  'Abre el instalador al tocar un APK. Android seguirá pidiendo confirmar cada instalación.':
      'Opens the installer when you tap an APK. Android will still ask you to confirm each installation.',
  'Revisar instalación de apps': 'Review app installation',
  'Mensajes SMS': 'SMS messages',
  'Lee y envía tus SMS desde el ordenador. Incluye los nombres de tus contactos.':
      'Read and send your SMS from the computer. Includes your contacts\' names.',
  'Permitir mensajes': 'Allow messages',
  'Contesta, cuelga y llama desde el ordenador; hablas por el teléfono.':
      'Answer, hang up and call from the computer; you talk through the phone.',
  'Permitir llamadas': 'Allow calls',
  'Solo los dispositivos emparejados pueden usar estas funciones. Puedes cambiarlas después en Ajustes.':
      'Only paired devices can use these features. You can change them later in Settings.',
  'Permitir control remoto': 'Allow remote control',
  'El teléfono podrá mover el ratón, escribir, controlar música y ver la pantalla.':
      'The phone will be able to move the mouse, type, control music and view the screen.',
  'Abrir Alero al iniciar sesión': 'Open Alero at sign-in',
  'Inicia la app y su conexión al iniciar sesión.':
      'Starts the app and its connection when you sign in.',
  'Abre Alero en el otro dispositivo y usa la misma red Wi-Fi o un cable USB. En Dispositivos, elige el equipo y comprueba el código en ambos.':
      'Open Alero on the other device and use the same Wi-Fi network or a USB cable. In Devices, choose the device and check the code on both.',
  'Ir a Dispositivos': 'Go to Devices',
  'Continuar': 'Continue',
  'Terminar sin emparejar': 'Finish without pairing',
  'COMUNICACIÓN': 'COMMUNICATION',
  'Tu ordenador no está conectado.': 'Your computer is not connected.',
  'Contraer menú': 'Collapse menu',
  'Ningún dispositivo': 'No device',
  'Conectado': 'Connected',
  'Cambiar de dispositivo': 'Switch device',
  'Conectar un dispositivo': 'Connect a device',
  'Administrar dispositivos': 'Manage devices',
  'Un archivo': 'One file',
  '{} archivos': '{} files',
  'Texto: «{}»': 'Text: “{}”',
  'Enviar a…': 'Send to…',
  'Ningún dispositivo conectado. Abre la app en el ordenador.':
      'No device connected. Open the app on the computer.',
  'Emparejar con {}': 'Pair with {}',
  'Comprueba que {} muestra este mismo código.':
      'Check that {} shows this same code.',
  'Código {}': 'Code {}',
  'No coinciden': 'They don\'t match',
  'Coinciden': 'They match',
  '{} · de {}': '{} · from {}',
  'Aceptar': 'Accept',
  'Las carpetas aún no se pueden enviar; se envían solo los archivos.':
      'Folders can\'t be sent yet; only the files are sent.',
  'Ningún dispositivo conectado.': 'No device connected.',
  'Conecta un dispositivo para enviar': 'Connect a device to send',
  'Suelta para enviar a {}': 'Drop to send to {}',
  'No se confirmó tu identidad.': 'Your identity wasn\'t confirmed.',
  'Clave incorrecta.': 'Wrong passphrase.',
  'Las dos claves no coinciden.': 'The two passphrases don\'t match.',
  'No se pudo comprobar tu identidad.': 'Couldn\'t verify your identity.',
  'No se pudo abrir la bóveda.': 'Couldn\'t open the vault.',
  'No se pudo descifrar la bóveda de este dispositivo. No se eliminó ningún dato.':
      'Couldn\'t decrypt this device\'s vault. No data was deleted.',
  'No se pudo completar la operación. Los elementos existentes permanecen cifrados.':
      'Couldn\'t complete the operation. Existing items remain encrypted.',
  'Nueva nota cifrada': 'New encrypted note',
  'Editar nota cifrada': 'Edit encrypted note',
  'Título': 'Title',
  'Contenido': 'Content',
  'Escribe un título para guardar la nota.': 'Enter a title to save the note.',
  'Guardar cifrada': 'Save encrypted',
  'Exportar sin cifrado': 'Export unencrypted',
  'El archivo exportado se guardará fuera de Alero Vault SIN cifrado. Cualquier aplicación con acceso al archivo podrá leerlo.':
      'The exported file will be saved outside Alero Vault WITHOUT encryption. Any app with access to the file will be able to read it.',
  'Exportar': 'Export',
  'Crea la clave de tu bóveda': 'Create your vault passphrase',
  'Alero Vault está bloqueado': 'Alero Vault is locked',
  'Usa tu huella o el PIN del teléfono para ver lo que guardaste.':
      'Use your fingerprint or the phone\'s PIN to see what you saved.',
  'Tus notas y archivos se cifran con esta clave y con tu cuenta de Windows. Alero no la guarda: si la olvidas, nadie puede recuperar el contenido.':
      'Your notes and files are encrypted with this passphrase and your Windows account. Alero doesn\'t store it: if you forget it, nobody can recover the content.',
  'Escribe la clave de tu bóveda.': 'Enter your vault passphrase.',
  'Clave': 'Passphrase',
  'Repite la clave': 'Repeat the passphrase',
  'Crear y abrir': 'Create and open',
  'Eliminar de Alero Vault': 'Delete from Alero Vault',
  '¿Eliminar «{}» de este dispositivo? No se puede deshacer.':
      'Delete “{}” from this device? This can\'t be undone.',
  'Bloquear ahora': 'Lock now',
  'Tus archivos y notas privados': 'Your private files and notes',
  'Solo se ven tras desbloquear, y se vuelven a bloquear al salir de aquí o de Alero. Se cifran en este dispositivo y no se sincronizan ni se comparten con el otro. Desinstalar Alero o restablecer el sistema puede hacer imposible recuperarlos.':
      'They\'re only visible after unlocking, and they lock again when you leave here or Alero. They are encrypted on this device and are not synced or shared with the other one. Uninstalling Alero or resetting the system may make them impossible to recover.',
  'Nueva nota': 'New note',
  'Proteger fotos y archivos': 'Protect photos and files',
  'Tu bóveda está vacía.': 'Your vault is empty.',
  'Nota cifrada': 'Encrypted note',
  'Foto cifrada · toca para verla': 'Encrypted photo · tap to view',
  'Archivo cifrado · toca para exportarlo': 'Encrypted file · tap to export',
  'Te quitó de sus dispositivos': 'Removed you from its devices',
  'Desconectado por ti': 'Disconnected by you',
  'Desconectado desde el otro dispositivo':
      'Disconnected from the other device',
  'Disponible': 'Available',
  '{} de {} · {}/s': '{} of {} · {}/s',
  'Cancelar {}': 'Cancel {}',
  'Progreso de {}': 'Progress of {}',
  'Recibido de': 'Received from',
  'Enviado a': 'Sent to',
  'Cancelado, de': 'Cancelled, from',
  'Cancelado, a': 'Cancelled, to',
  'Falló, de': 'Failed, from',
  'Falló, a': 'Failed, to',
  'Quitar del historial (no borra el archivo)':
      'Remove from history (does not delete the file)',
  'Mostrar en la carpeta': 'Show in folder',
  'Copiar la ruta': 'Copy the path',
  'Enviar de nuevo a {}': 'Send again to {}',
  'Copiar el nombre': 'Copy the name',
  'Quitar del historial': 'Remove from history',
  'Eliminar el archivo': 'Delete the file',
  '«{}» se borrará de este ordenador. No se puede deshacer.':
      '“{}” will be deleted from this computer. This can\'t be undone.',
  'No se pudo eliminar {}: otro programa lo tiene abierto.':
      'Couldn\'t delete {}: another program has it open.',
  'hoy {}': 'today {}',
  'Batería {} %{}': 'Battery {}%{}',
  'renombrar': 'rename',
  'eliminar': 'delete',
  'archivo': 'file',
  'archivos': 'files',
  'cancelado': 'cancelled',
  'activado': 'on',
  'desactivado': 'off',
  'ahora': 'now',
  'fotos': 'photos',
  'Sin acceso a: {}. ': 'No access to: {}. ',
  'desconocido': 'unknown',
  'frontal': 'front',
  'trasera': 'rear',
  'izq.': 'left',
  'der.': 'right',
  'esta app': 'this app',
  ', cargando': ', charging',
  'La carpeta y todo su contenido se borrarán':
      'The folder and all its contents will be deleted',
  'Se borrará': 'It will be deleted',
  'el nombre no es válido.': 'the name is not valid.',
  'ya existe otro con ese nombre.':
      'another one with that name already exists.',
  'ya no existe en el teléfono.': 'it no longer exists on the phone.',
  'la carpeta es de solo lectura. Quítala y vuelve a añadirla en el teléfono.':
      'the folder is read-only. Remove it and add it again on the phone.',
  'Android solo lo permite con «Todas las carpetas» activado en el teléfono.':
      'Android only allows it with “All folders” turned on on the phone.',
  'falta un permiso en el teléfono.': 'a permission is missing on the phone.',
  'esta ubicación no lo permite.': 'this location does not allow it.',
  'el teléfono lo rechazó.': 'the phone rejected it.',
  'Un adjunto': 'One attachment',
  '{} adjuntos': '{} attachments',
  ' · {} seleccionados': ' · {} selected',
  'Responder{}': 'Reply{}',
  ' a {}': ' to {}',
  // Alero Island
  'Activar Alero Island': 'Turn on Alero Island',
  'Una isla que baja desde el borde superior de la pantalla cuando pasas el ratón por el centro, con reproductor, archivos, notificaciones y llamadas del teléfono.': 'An island that drops from the top edge of the screen when you move the pointer to the centre, with the player, files, notifications and calls from your phone.',
  'Aspecto': 'Look',
  'Color de fondo': 'Background colour',
  'Grafito': 'Graphite',
  'Azul noche': 'Midnight blue',
  'Vino': 'Wine',
  'Bosque': 'Forest',
  'Color de acento': 'Accent colour',
  'Azul': 'Blue',
  'Verde': 'Green',
  'Coral': 'Coral',
  'Ámbar': 'Amber',
  'Violeta': 'Violet',
  'Blanco': 'White',
  'Tamaño': 'Size',
  'Pequeña': 'Small',
  'Mediana': 'Medium',
  'Grande': 'Large',
  'Tamaño exacto': 'Exact size',
  'Animaciones': 'Animations',
  'Normales': 'Normal',
  'Suaves': 'Soft',
  'Ninguna': 'None',
  'Respetar «reducir animaciones» del sistema': 'Follow the system\'s "reduce animations" setting',
  'Cuándo aparece': 'When it appears',
  'Donde esté el cursor': 'Where the pointer is',
  'Principal': 'Main',
  'Segunda': 'Second',
  'Tercera': 'Third',
  'Ancho de la zona de activación': 'Width of the trigger zone',
  'Espera antes de abrirse': 'Delay before opening',
  'Espera antes de cerrarse': 'Delay before closing',
  'Desplazamiento horizontal': 'Horizontal offset',
  'Ocultar con juegos y apps a pantalla completa': 'Hide during games and full-screen apps',
  'Atajo para abrirla con el teclado': 'Keyboard shortcut to open it',
  'Pulsa la combinación…': 'Press the combination…',
  'Grabar atajo': 'Record shortcut',
  'Mayús': 'Shift',
  'Quitar atajo': 'Remove shortcut',
  'Qué muestra': 'What it shows',
  'Enviar archivos arrastrando': 'Send files by dragging',
  'Archivos entrantes': 'Incoming files',
  'Llamadas entrantes': 'Incoming calls',
  'Estado y batería del teléfono': 'Phone status and battery',
  'Conexión y desconexión de dispositivos': 'Device connect and disconnect',
  'Funciones de ordenador': 'Computer features',
  'Claude Code y Codex trabajando': 'Claude Code and Codex at work',
  'Avisos': 'Alerts',
  'Abrirse sola con llamadas, archivos y notificaciones': 'Open by itself for calls, files and notifications',
  'Segundos visible': 'Seconds visible',
  'Sonido en llamadas y archivos entrantes': 'Sound for calls and incoming files',
  'Permisos y preguntas de Claude Code': 'Claude Code permissions and questions',
  'Sonido cuando Claude Code pregunta': 'Sound when Claude Code asks',
  'Espera a Claude Code antes de preguntar en el terminal': 'Wait for an answer before Claude Code asks in the terminal',
  'Hex': 'Hex',
  'Adjuntar archivo': 'Attach file',
  'Buscar': 'Find',
  'Wi-Fi, Bluetooth, Rotación, Bloquear, Compartir internet, las cámaras y Captura aparecen cuando el teléfono tiene la depuración inalámbrica activa.': 'Wi-Fi, Bluetooth, Rotation, Lock, Hotspot, the cameras and Screenshot appear when the phone has wireless debugging on.',
  'Arrastra para ordenar y enciende los que quieras en la isla (hasta {}).': 'Drag to reorder and turn on the ones you want on the island (up to {}).',
  'La isla muestra hasta {} controles: apaga otro antes.': 'The island shows up to {} controls: turn another one off first.',
  'Sonido, vibrar o silencio': 'Sound, vibrate or silent',
  'Compartir internet': 'Hotspot',
  'Alero': 'Alero',
  'Estilo de color': 'Color style',
  'Fondo de pantalla': 'Wallpaper',
  'Turquesa': 'Turquoise',
  'Oliva': 'Olive',
  'Color': 'Color',
  'cargando': 'charging',
  'con batería': 'on battery',
  'Paleta tonal de Material 3 Expressive, del fondo de pantalla o del color que elijas. El reproductor toma el color de la carátula. Formas, iconos y animaciones no cambian.': 'Material 3 Expressive tonal palette, from the wallpaper or the color you choose. The player takes the cover art\'s color. Shapes, icons and motion stay the same.',
  'Alero está al día.': 'Alero is up to date.',
  'Alero {} disponible': 'Alero {} available',
  'Actualizar ahora': 'Update now',
  'Reiniciar': 'Restart',
  'Descargando Alero {}': 'Downloading Alero {}',
  'Alero {} instalado.': 'Alero {} installed.',
  'No se pudo buscar actualizaciones: {}': 'Couldn\'t check for updates: {}',
  'No se pudo actualizar: {}': 'Couldn\'t update: {}',
  'Permite instalar apps desde Alero y vuelve a pulsar Actualizar.': 'Allow installing apps from Alero, then tap Update again.',
  'La actualización no trae una huella SHA-256 válida.': 'The update has no valid SHA-256 checksum.',
  'La descarga no coincide con la huella SHA-256 publicada. No se instaló.': 'The download doesn\'t match the published SHA-256 checksum. It was not installed.',
  'Buscar actualizaciones al abrir': 'Check for updates on open',
  'Consulta las versiones publicadas en GitHub (k0op4/Alero) sin enviar datos tuyos.': 'Looks at the releases published on GitHub (k0op4/Alero) without sending any data about you.',
  'Buscar actualizaciones': 'Check for updates',
  'Versión instalada: {}': 'Installed version: {}',
  '{} archivos recibidos ({})': '{} files received ({})',
  '{} archivos enviados': '{} files sent',
  '{} archivos cancelados': '{} files cancelled',
  '{} de {} archivos completados': '{} of {} files completed',
  '{} archivos finalizados': '{} files finished',
  '{} de {} listos': '{} of {} done',
  'Recibiendo {} archivos': 'Receiving {} files',
  'Cancelar todos': 'Cancel all',
  'Progreso de todos': 'Progress of all of them',
  'Aceptar todos': 'Accept all',
  '{} y {} más': '{} and {} more',
  'Borrar historial': 'Clear history',
  'Sin leer': 'Unread',
  'Pasando al teléfono para {}… {} %': 'Handing over to the phone for {}… {} %',
  'El teléfono recibió el archivo, pero no pudo abrir {}.': 'The phone received the file but could not open {}.',
  'Listo en el teléfono: toca el aviso de Alero para adjuntarlo en {} y pulsa enviar.': "Ready on the phone: tap Alero's notice to attach it in {} and press send.",
  'Se abrió {} en el teléfono con el archivo: pulsa enviar allí.': '{} opened on the phone with the file: press send there.',
  'El teléfono prepara el archivo…': 'The phone is preparing the file…',
  'Enviado por {}.': 'Sent through {}.',
  '{} no acepta ese tipo de archivo.': '{} does not take that kind of file.',
  'Marcar todo como leído': 'Mark all as read',
  '{}: listo': '{}: done',
  'Diagnóstico de red': 'Network diagnostics',
  'Diagnosticar': 'Diagnose',
  'Comprueba la red, el descubrimiento y si los dispositivos emparejados responden, y te dice qué cambiar.': 'Checks the network, discovery and whether paired devices answer, and tells you what to change.',
  'Sin red local': 'No local network',
  'Red local: {}': 'Local network: {}',
  'Conecta este dispositivo a una red Wi-Fi o Ethernet. Si usas VPN, prueba sin ella.': 'Connect this device to a Wi-Fi or Ethernet network. If you use a VPN, try without it.',
  'Alero escucha en su puerto': 'Alero is listening on its port',
  'Reinicia Alero. Si sigue igual, otro programa puede estar usando el puerto {}.': 'Restart Alero. If it persists, another program may be using port {}.',
  'Descubrimiento en la red': 'Discovery on the network',
  'El puerto UDP de descubrimiento está ocupado o bloqueado. Reinicia Alero y permítelo en el firewall.': 'The UDP discovery port is busy or blocked. Restart Alero and allow it in the firewall.',
  'Dispositivos a la vista: {}': 'Devices in sight: {}',
  'No se ve ningún dispositivo': 'No device in sight',
  'Abre Alero en el otro dispositivo y comprueba que ambos están en la misma red. Algunos routers aíslan a los clientes (aislamiento AP o red de invitados) y hay VPN o subredes distintas que lo impiden.': 'Open Alero on the other device and check both are on the same network. Some routers isolate clients (AP isolation or guest network), and a VPN or different subnets also get in the way.',
  '{} responde': '{} answers',
  '{} no responde': '{} does not answer',
  'Aún no se conoce su dirección. Abre Alero en ese dispositivo.': 'Its address is not known yet. Open Alero on that device.',
  'Si el router aísla a los clientes o es una red de invitados, no podrán verse. En Windows, permite Alero en el Firewall de Windows Defender para redes privadas. Comprueba que no hay VPN ni subredes distintas.': 'If the router isolates clients or this is a guest network, they cannot see each other. On Windows, allow Alero in Windows Defender Firewall for private networks. Check there is no VPN or different subnets.',
  'Teléfono disponible por cable USB': 'Phone available over USB cable',
  'Sin teléfono por cable USB': 'No phone over USB cable',
  'Conecta el teléfono con el cable y activa «Depuración USB»: Alero conectará solo por el cable.': 'Plug in the phone and turn on "USB debugging": Alero will connect over the cable by itself.',
  'Conectado por cable USB': 'Connected by USB cable',
};
