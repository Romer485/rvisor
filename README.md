# Rvisor 0.6.0 — más cerca de Fotos de Windows

## Novedades 0.6.0

- Girar en el visor se guarda en el archivo. En JPEG y TIFF solo cambia la marca de orientación, sin recomprimir; PNG y BMP se reescriben sin pérdida.
- Al guardar una edición se conservan la fecha de captura, los datos de la cámara y el color. El respaldo de la original queda oculto en la misma carpeta.
- Abre WebP y reproduce GIF y WebP animados. AVIF y HEIC dependen de las extensiones de imagen de Windows.
- La foto anterior sigue en pantalla hasta que la siguiente está lista; las vecinas se preparan antes.
- Orden natural (foto 2 antes que foto 10), y por fecha. Galería continua, agrupada por mes al ordenar por fecha.
- Tema claro, oscuro o igual que Windows. Tamaños correctos con 125 %, 150 % y varios monitores.
- Editor con cuatro pestañas (Recortar, Ajustar, Filtros, Dibujar), cambios en vivo y un único botón Guardar.
- Doble clic para ver al tamaño real, presentación a pantalla completa y edición de hasta 65 megapíxeles.

Dependencias: image-webp (MIT o Apache-2.0) y gif (MIT o Apache-2.0). Las secciones siguientes describen versiones anteriores.

## Novedades 0.5.2 y 0.5.3

- Aviso de versiones nuevas: al abrir, como máximo una vez al día, consulta por HTTPS el archivo version.txt de la última publicación de este repositorio. Si hay una versión mayor, pregunta antes de descargar. Comprueba el SHA-256 y abre el instalador, que pide permiso de administrador.
- Menú contextual: Buscar actualizaciones…
- Es la única conexión a internet que inicia Rvisor. No envía fotos ni datos del usuario.

## Publicar una versión

1. Cambiar la versión en Cargo.toml, Cargo.lock, Rvisor.rc e installer/Rvisor.iss.
2. Compilar, pasar las pruebas y generar el instalador.
3. En este repositorio, crear la publicación vX.Y.Z con Rvisor_X.Y.Z_Setup.exe y version.txt (líneas version=X.Y.Z y sha256=...).

# Rvisor 0.5.1 — fidelidad visual

## Qué se corrigió

El usuario observó que Fotos de Windows mostraba más detalle que Rvisor. En 0.5.0 el visor siempre limitaba el lado mayor decodificado a 2560 píxeles y el render final usaba escalado GDI básico / Direct2D lineal. 0.5.1 prioriza fidelidad de la imagen, sin cambiar el diseño ni agregar IA.

- Fotos hasta 22 megapíxeles se decodifican con WIC a sus dimensiones originales desde el inicio. Imágenes mayores mantienen una vista previa de lado máximo 4096, interpolación WIC HighQualityCubic (Fant de respaldo); miniaturas de 200 px.
- Motor Lanczos3 adaptativo propio de Rust (quality.rs), separable, antialias al reducir, filtro de 6 taps al ampliar, cálculo solo de la región visible, borde físico de imagen, hasta cuatro hilos, sin crates externos. Caché de un único cuadro que se invalida al variar imagen, geometría o estado. Funciona también para el render estático de GPU y en edición.
- En tamaño real 100 % se omite el filtro y se presenta un píxel por píxel de origen cuando la decodificación es completa. Al arrastrar o mover el zoom se usa un render provisional rápido; el cuadro definitivo se genera al soltar o tras 130 ms sin interacción. Los píxeles del archivo no se sobrescriben al visualizar.
- Comparación real en la misma máquina: JPEG de 4000×3000: versión anterior 2560×1920; versión nueva 4000×3000. 2,44 veces más píxeles de origen. 29 pruebas aprobadas. Captura de patrón PNG al 100 %: 16490 muestras RGB, cero diferencias respecto al original.
- No es una demostración de superioridad a Microsoft Fotos: no tenemos las dos fotos comparadas por el usuario ni una medición controlada de esa aplicación. Comparar mismos archivos, zoom y monitor. A tamaños pequeños, detalles de frecuencia mayor que la pantalla se integran por antialias en lugar de crear líneas falsas; al 100 % aparecen fielmente.
- La decisión de priorizar fidelidad supone mayor memoria: JPEG 12 MP, GDI 73,68 MiB, GPU 112,82 MiB; las cifras corresponden a pruebas con ventana oculta, no al pico de edición ni a arranque total. GDI sigue predeterminado; ejecutar '--gpu' si se desea.
- Siguiente tarea: decodificar regiones de imágenes de más de 22 MP en zoom, ICC del archivo/monitor, HDR y 10/16 bits, y medir calidad contra otras aplicaciones de forma controlada. El filtro de pantalla no cambia los algoritmos de exportación ni garantiza perfiles de color correctos. En pantallas con vista de más de 9 MP se usa el fallback GDI/Direct2D.

Documentación de soporte:
https://learn.microsoft.com/windows/win32/api/wincodec/ne-wincodec-wicbitmapinterpolationmode
https://learn.microsoft.com/windows/win32/api/wingdi/nf-wingdi-setstretchbltmode

## Funciones heredadas de Rvisor 0.5.0 (vigentes salvo los límites y cifras de rendimiento actualizados arriba)

Rvisor es un visor original en Rust con Win32, WIC y render GDI de doble búfer. Identidad grafito/naranja; fotografía protagonista. Sin WebView, IA, modelos descargados, servicios residentes, nube, telemetría ni dependencias externas de Cargo. Un adaptador pequeño C++/WinRT usa el SDK de Windows solo para servicios nativos (compartir, imprimir y papelera). El ejecutable x64 incorpora su icono y el CRT estático.

## Uso

Extrae el ZIP y ejecuta Rvisor.exe. Rust y Visual Studio solo son necesarios para compilar, no para abrirlo. Abre una foto o carpeta, arrastra archivos o elige Rvisor desde Abrir con de Windows. No modifica las asociaciones por sí mismo.

## Novedades 0.5.0

- Clic derecho sobre la foto y Shift+F10: menú nativo con copiar imagen, copiar archivo, compartir, imprimir, papelera, guardar como, abrir con, copiar ruta, mostrar en carpeta, cambiar tamaño, fondo de escritorio, tira de fotos, presentación, información, pantalla completa y motor GPU. Las acciones se desactivan cuando no hay una foto aplicable. También se accede mediante los tres puntos.
- Editor de recorte con lienzo de ancho completo, cuadrícula de tercios, ocho tiradores, traslado de marco y proporciones libre, 1:1, 4:3, 3:2, 16:9 y 9:16. Giro y espejo, enderezado ±45° con control de ángulo y botón Aplicar ángulo; conserva el tamaño del lienzo y deja bordes transparentes. Aplica recorte con el botón o Enter. Al abrir el editor comienza en recorte.
- Pestaña Luz y color: brillo, contraste, saturación, temperatura y exposición; preview de hasta 1280 px y procesamiento de resolución completa cuando se aplica. Comparación antes/después de cambios pendientes. Pestaña de filtros clásicos: seis presets sin IA. Dibujo con lápiz. Deshacer/rehacer y restablecer.
- El guardado incluye los ajustes y recortes pendientes. Cambiar de herramienta confirma las operaciones pendientes en el historial. Sí guarda una copia, No descarta y sale, Cancelar conserva la edición. Si falla o se cancela el guardado, se mantiene la edición.
- Guardar como copia byte a byte cuando el archivo no se modifica y conserva su extensión, o exporta PNG, JPG, BMP, TIFF. Guardar original requiere confirmación y genera respaldo de los bytes originales.
- Portapapeles DIBV5 con transparencia, copia de archivo CF_HDROP Unicode, exportación protegida y papelera con confirmación sin ruta alternativa de borrado permanente. Compartir abre el selector nativo, no envía nada automáticamente.
- Tira de hasta siete fotos cercanas: carga asíncrona bajo demanda; galería con búsqueda y miniaturas por página. Sin indexación global de carpetas.
- Escalado GDI rápido durante interacción y de alta calidad al quedar quieto. Zoom centrado en puntero, desplazamiento, rueda y deslizador logarítmico. Direct2D opcional. Procesamiento de color con hasta cuatro hilos acotados cuando el tamaño lo justifica; reutilización de la vista reducida.

## Atajos

Ctrl+O abrir · Ctrl+S guardar como/copia · Ctrl+C copiar imagen · Ctrl+Mayús+C copiar ruta · Ctrl+P imprimir · Supr papelera · Shift+F10 contextual · F tira de fotos · F5 presentación · F11 pantalla completa · Home ajustar · Ctrl+Z/Y deshacer/rehacer · Esc volver/cancelar · flechas navegar o mover el marco de recorte.

## Rendimiento y verificación

29 pruebas automatizadas aprobadas en 0.5.1. Resultados concretos en Pruebas.txt. Las imágenes QA se generan con las mismas funciones de dibujo del ejecutable sobre un búfer fuera de pantalla; en contexto se renderizan las filas de menú, no se simula una interacción efectiva del sistema.

## Límites y pendientes reales

- Decodificación y edición completas hasta 22 MP; las imágenes superiores conservan una vista previa WIC de hasta 4096 px de lado mayor. Imágenes de más de 160 MP rechazadas. El formato y el códec instalado determinan qué se puede abrir; HEIC/RAW necesitan compatibilidad WIC. No se promete abrir todo formato ni procesar todos los fotogramas animados.
- No se conservan todos los EXIF, ICC o metadatos en una imagen editada o convertida; la copia intacta en igual extensión sí conserva los bytes. No hay borrado generativo, OCR, búsqueda semántica, nube ni IA.
- La impresión, panel Compartir, papelera y fondo se compilaron contra API de Windows; no se ejecutaron acciones destructivas ni cambios de escritorio en los archivos del usuario. Validar con copias de prueba, impresora apropiada y una cuenta/dispositivo compatibles. Verificar clic derecho real, menús y teclado, DPI/monitores múltiples, Snap Layouts, escalado prolongado y uso real de formatos.
- Enderezado aplica al pulsar el botón, no previsualiza continuamente la rotación. Transparencia visible con damero en edición. Comparar refiere al estado antes de los ajustes pendientes.
- La memoria durante edición a resolución completa y el historial puede ser considerablemente superior a la cifra del visor; se conservan hasta cinco estados por pila y un presupuesto aproximado de 96 MiB por pila, conservando al menos uno. GPU opcional consume más memoria.

## Compilación

Desde Developer Command Prompt x64 de Visual Studio 2022 con SDK de Windows y C++/WinRT, Rust stable x86_64-pc-windows-msvc:
    cargo test --offline
    cargo build --release --offline

Código sin crates externos. .cargo/config.toml fija CRT estático para el objetivo MSVC x64. build.rs compila icono VERSIONINFO y adaptador nativo. El ejecutable generado está en target/release/rvisor.exe.

## Instalador

Con Inno Setup 6.3 o posterior, después de compilar:
    ISCC.exe installer\Rvisor.iss

El resultado queda en installer/Output. Pide permiso de administrador solo al instalar, agrega Rvisor a Abrir con y ofrece abrir Configuración para elegirlo como visor predeterminado.

## Documentación consultada

- Menú contextual Win32: https://learn.microsoft.com/windows/win32/menurc/wm-contextmenu y https://learn.microsoft.com/windows/win32/api/winuser/nf-winuser-trackpopupmenu
- WIC: https://learn.microsoft.com/windows/win32/wic/-wic-about-windows-imaging-codec
- Compartir con apps de escritorio: https://learn.microsoft.com/windows/apps/develop/ui-input/share-data
- IFileOperation: https://learn.microsoft.com/windows/win32/api/shobjidl_core/nn-shobjidl_core-ifileoperation
- Impresión: https://learn.microsoft.com/windows/win32/dlgbox/print-dialog-box
- Rust scoped threads: https://doc.rust-lang.org/std/thread/fn.scope.html
- Formatos clipboard: https://learn.microsoft.com/windows/win32/dataxchg/clipboard-formats