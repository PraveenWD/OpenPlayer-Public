// One spatial pass, shared by the desktop and Android renderers. Work on
// local colour differences, before subtitles. Preserve HDR headroom and alpha.
vec3 opPicture(vec3 centre, vec3 mean, float noise, float detail) {
    vec3 delta = centre - mean;
    float contrast = dot(abs(delta), vec3(0.2126, 0.7152, 0.0722));
    float edge = smoothstep(0.012, 0.086, contrast);
    vec3 smoothColour = centre - delta * (1.0 - edge) * noise;
    vec3 sharpen = clamp(delta, vec3(-0.065), vec3(0.065)) * edge * detail;
    return clamp(smoothColour + sharpen, vec3(0.0), max(centre, vec3(1.0)));
}
