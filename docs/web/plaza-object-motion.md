# Platz am Hafen

Ein achtsekündiger Prototyp mit fester Kamera. Der Mann im grauen T-Shirt verlässt die linke Gruppe und kommt neben dem Foodtruck zum Stehen. Die vier anderen Personen und der Hafen bleiben während der Wiedergabe pixelstabil.

## Website-Modul

`website/object-motion/plaza-people.js` registriert `window.FlarePeopleMotion.mount(frame, options)`. Der Controller bietet `ready`, `play(state, animate)`, `settle()` und `destroy()`. Die drei Zustände sind `a` an der Hafenmauer, `b` beim Foodtruck und `planned` als ruhiger Platz mit den vier anderen Figuren. Ein erneuter Aufruf von `play('b', true)` beginnt den Weg von vorn.

Die optionale Konfiguration `initial`, `clip`, `start`, `end`, `empty` erlaubt absolute, relative oder eingebettete Asset-URLs. Ein sichtbarer Zustand lädt zuerst sein WebP-Standbild. Nur ein sichtbarer animierter Wechsel nach `b` fordert `plaza-walk.mp4` an. Bei pausierter Bewegung, Reduced Motion, Save-Data, versteckter Seite oder außerhalb des Viewports endet die Wiedergabe. Die Originalszene im Markup bleibt bei einem Ladefehler verfügbar. Der MP4-Export enthält dieselbe Canvas-Komposition wie der Prototyp. Die Website benötigt die Gangatlanten nicht.

## Eigenständiger Prototyp

Die folgenden Namen beziehen sich auf `prototypes/plaza-life/`.

- `index.html` lokal öffnen. Abspielen, Pause, Zeitleiste und Wiederholen sind verfügbar. Bei reduzierter Bewegung wartet die Wiedergabe auf den Startknopf.
- `plaza-life.mp4` ist der stumme 1280 × 720 große Export mit 30 Bildern pro Sekunde. Nach der Ankunft hält er das Schlussbild. `plaza-filmstrip.jpg` zeigt vier Zeitpunkte.
- `window.plazaPreview.ready` meldet, dass die lokalen WebP-Ressourcen geladen sind. `.duration` liefert die Dauer in Sekunden. `.seek(seconds)` pausiert und zeichnet exakt den angegebenen Zeitpunkt. Diese API bezieht sich auf das eigenständige Vorschaudokument.
- Die Szene verwendet dieselben 1672 × 941 Koordinaten wie das Originalbild. `walker.webp` und `arrival.webp` enthalten jeweils 40 Posen in acht Spalten mit 253 × 344 Pixel großen Zellen. `contacts.js` enthält die pro Pose berechneten Schuhpositionen. Die bestehenden Atlasdateien und Bodenkontakte gehören zusammen.

## Herkunft und Ausführung

Einzige Bildquelle war das vom integrierten Bildgenerator eigens erstellte Projektmotiv `../../website/urban-plaza-v2.webp`. Die Hintergrundretusche wurde auf den ursprünglichen Standort des Mannes begrenzt und dort weich in das Original eingesetzt. Zwei Figurenstudien nutzen denselben 145 × 389 Pixel großen Ausschnitt des Mannes aus diesem Motiv. Der erste Entwurf diente zur Qualitätsprüfung. Die verwendeten Bewegungsphasen leiten sich aus der zweiten Figur ab.

Für die Figur wurden die Texturen von Kopf, Oberkörper, Armen, Beinen und Schuhen aus derselben Pose entnommen. Ein verformbares Raster legt die Texturen auf Schulter-, Ellbogen-, Hüft-, Knie- und Sprunggelenke. Die Füße rollen vom Fersen- zum Ballenkontakt, das Becken hebt und senkt sich. Die Bewegung in die Tiefe reduziert die projizierte Körpergröße. Die letzten Schritte enden beidfüßig am Foodtruck. Zwei Kontaktschatten und ein aus der jeweiligen Silhouette projizierter Schatten verankern die Figur auf dem Platz.

Es handelt sich um eine zweidimensionale Bewegungsstudie mit festem Blickwinkel. Das wiederholte Schrittbild und die geringe Drehung des Oberkörpers sind bei längerer Betrachtung sichtbar. Das Video wurde direkt aus derselben Canvas-Zeichenroutine exportiert. Der Prototyp läuft unabhängig vom Produktmodul.

## Bildaufträge

### Hintergrundplatte

Precisely retouch the provided image. The sole change is to completely remove ONE man, the third adult from left: shaved head, gray T-shirt, black jeans, black shoes, arms folded, in front of the square concrete wall near the left group. Remove his contact shadow as well. Inpaint the gap with exactly the same waterfront railing, asphalt, concrete wall and pavement that continue from adjacent pixels. Preserve the woman to his left (including her gesturing hand) and the man in hoodie on far left. Preserve the other two people on right, the entire environment, the light, aspect ratio, crop, camera, textures and building lines. This is a technical clean background plate for fixed-camera animation. Pixel-aligned with input, no shifts or restyling. Return full landscape frame identical in dimensions and composition to reference.

### Erste Bewegungsstudie

Generate a character animation sprite sheet, transparent RGBA canvas, 3 columns by 2 rows, SIX full-body poses of IDENTICALLY the man in the cropped reference. Wide canvas 3:2. All six copies SAME SIZE and SAME VIEW, each centered in its own equal cell, both shoes visible and with ample blank transparent margins. No numbers, grid, scene or floor, no shadows on floor, no text. Preserve his actual appearance: adult Black man close-shaved hair, short dark beard, matte plain slate gray crewneck tee, dark loose black jeans, black low-top sneakers with off-white soles. Realistic AAA character proportions, consistent coral late sunlight from left rear, subtle soft fill. EVERY pose faces and walks toward the RIGHT edge at a slight diagonal away from camera (view his rightward profile and back, head faces right). Keep camera completely fixed. These six frames must progress through a casual full bipedal walk cycle with alternating arm swings, weight transfer and bent knees, no duck walk or exaggerated running. First row left to right: 1. left heel forward in contact, right leg extended back, opposite right arm forward; 2. loading and passing: left planted under hips, right knee bends, right heel lifts; 3. right knee swinging through and leading, left leg trailing, arms trading. Second row left to right: 4. right heel forward in contact, left extended behind, opposite left arm forward; 5. right leg planted under hips, left foot lifted and left knee bent in passing; 6. left knee swings ahead early, right leg trails, arms trading. Feet alternate near/far. Same face, build, clothing and light across the entire sheet. Full silhouette of each separate person must be entirely isolated on transparent background. No cutoffs. Natural relaxed gait, production video-game character motion study.

### Verwendete Figurenstudie

Character-movement continuity reference for the same adult man as the reference photo: shaved head, short beard, medium-dark skin, plain mid-gray crewneck short-sleeve tee, straight black denim trousers, low black off-white-soled sneakers. Create four distinct full-body cutouts in a precise 2x2 grid on transparent background. Match the plate's cinematic late afternoon light on contours and subdued shadows. All four seen from a fixed street-level camera from his LEFT SIDE, nose pointing toward the RIGHT edge of the image. Four isolated whole people. Top LEFT: rightward walking contact pose with the near-camera arm visibly stretching BEHIND his hip toward image left, the far arm swung FORWARD toward image right; near leg long extended AHEAD and far leg extended behind. Top RIGHT: passing pose with NEAR arm still trailing and far arm forward, one knee bent and foot lifted moving forward, opposite leg fully supporting him beneath the pelvis. Bottom LEFT: nearing destination, short, slow step, arms relaxed, he starts to look towards a friend at right, no crossed arms. Bottom RIGHT: stationary, comfortable standing at destination, both feet planted slightly apart, arms loosely folded as he looks slightly right toward friends. Consistent adult, age, casual clothes, camera, scale and identity across all four poses. Composed as individual isolated cutouts for an AAA open-world game, texture-sharp with articulated 3D volume, believable shoes and anatomically natural proportions. Exact 2 by 2 sheet, no overlapping silhouettes, no labels, floors, environment or cast shadows. Each cell has thin clear margins around shoes, fingers and head.

