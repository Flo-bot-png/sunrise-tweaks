fn no_pumpkin(input: &ScreenInputs, value: Vec<ScreenQuad>) -> Vec<ScreenQuad> {
    if !::mod_sunrise_tweaks::no_pumpkin() {
        return value;
    }
    // Die Kürbis-Ansicht hat im GUI-Atlas ihre eigene Stelle: genau die Vierecke, die von dort
    // zeichnen, fallen weg. Ohne Kürbis-Bild im Atlas bleibt alles, wie es ist.
    let Some(r) = input.sprites.get("misc/pumpkinblur") else {
        return value;
    };
    let rect = [r.u0, r.v0, r.u1, r.v1];
    let mut value = value;
    value.retain(|quad| quad.vertices[0].rect != rect);
    value
}
