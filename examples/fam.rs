fn main() {
    let mut f = cosmic_text::FontSystem::new();
    println!("{}", f.locale());
    let mut v: Vec<String> = f
        .db_mut()
        .faces()
        .filter(|x| {
            let n = &x.families[0].0;
            [
                "Sitka",
                "Segoe UI",
                "Nirmala",
                "Yu",
                "Malgun",
                "Georgia",
                "Bahn",
                "Times",
                "Dubai",
                "Constantia",
                "Palatino",
            ]
            .iter()
            .any(|p| n.starts_with(p))
        })
        .map(|x| {
            format!(
                "{} {} {:?} {}",
                x.families[0].0, x.weight.0, x.style, x.post_script_name
            )
        })
        .collect();
    v.sort();
    for l in v {
        println!("{l}")
    }
}
