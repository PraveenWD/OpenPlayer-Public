// Display-only adjustment, before captions. One texture sample total.
// Components are smart gain, shadow lift, shoulder and local contrast.
vec3 opBoost(vec3 rgb, float level, vec4 options, float hdr) {
    if (level == 1.0) return rgb;
    if (level <= 0.0) return vec3(0.0);
    float energy = max(0.0, dot(rgb,vec3(.2126,.7152,.0722)));
    float peak = max(0.0, max(rgb.r, max(rgb.g,rgb.b)));
    // Compress the guide, not the signal. Leave headroom for HDR highlights.
    float guide = mix(min(energy,1.0),energy/(energy+.25),hdr);
    float shadow = 1.0 - smoothstep(.025,.55,guide);
    float change = level - 1.0;
    float gain = level;
    if (change > 0.0) {
        gain = 1.0 + change * mix(1.0,.78+.32*shadow,options.x);
        gain += .34*options.y*change*shadow;
        gain += .11*options.w*change*(2.0*guide-1.0);
        if (options.z > .5 || hdr > .5) {
            // Smooth roll-off. Preserve colour ratios and avoid clipping
            // individual components when the brightest channel reaches white.
            float white = mix(1.0,max(1.0,peak),hdr);
            float k = min(1.0,peak/white);
            gain = gain / (1.0 + (gain-1.0)*k);
        }
    } else {
        gain *= 1.0 + .13*options.y*(-change)*shadow;
        gain *= 1.0 + .07*options.w*(-change)*(2.0*guide-1.0);
        gain *= 1.0 + .1*options.x*(-change)*(1.0-guide);
    }
    return rgb * gain;
}
