var ink = i.fill;
if i.radii.y > 0.0 {
    // The band is shared in text-box coordinates, then encoded in each quad's coordinates so
    // translations, spring scales and cached layer origins carry it with the text.
    let x = (select(screen.x, i.p.x, rotated) - i.rect.x) / i.rect.z;
    let band = clamp(1.0 - abs(x - i.radii.x) * i.radii.y, 0.0, 1.0);
    ink = mix(i.fill, i.border, band);
}
col = ink * pow(cov, i.params.w);
