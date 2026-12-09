fn fullbright(effects: &mut PlayerEffects) {
    // Unser Nachtsicht-Effekt: unendlich, „ambient“, ohne Partikel und ohne Symbol. So vergibt ihn
    // das Spiel selbst nie; daran erkennen wir ihn beim Ausschalten wieder und lassen einen echten
    // Nachtsicht-Effekt (Trank, Befehl) in Ruhe.
    let ours = |e: &::sunrise_level::effects::EffectInstance| {
        e.id == "night_vision" && e.duration == -1 && e.ambient && !e.visible && !e.show_icon
    };
    if ::mod_sunrise_tweaks::fullbright() {
        if effects.get("night_vision").is_none() {
            let night = ::sunrise_level::effects::EffectInstance::new("night_vision", -1, 0);
            let _ = effects.add(night.with_flags(true, false));
        }
    } else if effects.list.iter().any(|e| ours(e)) {
        effects.list.retain(|e| !ours(e));
    }
}
