# elcat studio — Guía de uso del logo

## 1. El logo
**Idea:** un michi asoma detrás de su cámara, como un fotógrafo. La lente naranja repite el color del gato, así que el gato y la cámara forman una sola pieza.

**Versiones**
| Versión | Archivo | Cuándo usarla |
|---|---|---|
| Horizontal | `svg/elcat-horizontal-*.svg` | Versión principal: web, encabezados, presentaciones |
| Apilada | `svg/elcat-stacked-*.svg` | Espacios cuadrados o angostos, pantalla de inicio |
| Símbolo | `svg/elcat-symbol-*.svg` | Avatares, redes, dentro de la app |
| Símbolo chico | `svg/elcat-symbol-small-*.svg` | Menos de 32 px: ojos más grandes y sin flash |
| Ícono de app | `svg/elcat-app-icon.svg` (y `-small`) | Ícono de la app, favicon, dock y barra de tareas |

**Sufijos de color:** `color` para fondo claro · `color-dark` para fondo oscuro · `black` · `white` · `mono-orange`.

## 2. Modo claro y modo oscuro
- **App con fondo blanco o claro:** usa `color` (michi mandarina, cámara tinta, texto tinta).
- **App con fondo negro u oscuro:** usa `color-dark` (michi mandarina, cámara crema, texto crema).
- **Fondo mandarina o una foto:** usa `white` o `black`, el que más contraste dé.
- **Favicon e ícono:** usa siempre el ícono sobre la placa tinta, que se ve bien en pestañas claras y oscuras.

## 3. Espacio de respeto
Deja libre alrededor del logo, por todos los lados, al menos **el diámetro del lente de la cámara**. Esa medida crece y se achica junto con el logo.

## 4. Tamaño mínimo
| Versión | Pantalla | Impresión |
|---|---|---|
| Horizontal | 120 px de ancho | 30 mm de ancho |
| Apilada | 64 px de ancho | 18 mm de ancho |
| Símbolo | 32 px (por debajo, usa el *símbolo chico*) | 8 mm |
| Favicon | 16 px (`web/favicon.ico`) | — |

## 5. Color
| Nombre | HEX | RGB | CMYK (aprox.) |
|---|---|---|---|
| Mandarina | #FF7A1A | 255 · 122 · 26 | 0 · 60 · 95 · 0 |
| Tinta | #1C1A22 | 28 · 26 · 34 | 75 · 70 · 55 · 85 |
| Crema | #FFF4E8 | 255 · 244 · 232 | 0 · 4 · 8 · 0 |

Para impresión, verifica los valores CMYK y Pantone con una prueba de imprenta: aquí son aproximados.
**Accesibilidad:** el texto pequeño de la interfaz va en tinta o crema. La mandarina queda para el logo, los botones con texto tinta y los acentos.

## 6. Tipografía
- **Logotipo:** Poppins Bold ("elcat") + Poppins Regular ("studio"), con el espaciado ajustado y convertido a curvas. No hace falta volver a escribirlo.
- **Interfaz y web:** Poppins para títulos, y para el texto Inter o la fuente del sistema (`system-ui, sans-serif`).
- **Licencia:** Poppins e Inter son SIL Open Font License, de uso libre, también comercial y en logos.

## 7. No hacer
No estirar ni deformar · no cambiar los colores fuera de la paleta · no girar · no agregar sombras, contornos ni degradados · no separar ni reacomodar el michi, la cámara y el texto · no poner el logo `color` sobre fondo oscuro (para eso existe `color-dark`) · no escribir "elcat studio" con una fuente en lugar de usar el archivo.

## 8. Archivos web
La carpeta `web/` trae `favicon.ico`, `favicon.svg`, los íconos PNG, `site.webmanifest` y `head-snippet.html`, que contiene las etiquetas para pegar en el `<head>` de tu sitio.

## Notas
- No se hizo una búsqueda de marca. Antes de registrar, conviene una búsqueda profesional y una búsqueda inversa de imagen.
- Los archivos maestros son SVG: todo está en curvas, sin texto vivo ni imágenes incrustadas.
