// Linear light, then the response curve from the original Eclipse study.
// The first level spreads each point over four pixels. Higher levels restore
// diffuse light at progressively wider angles without blurring the silhouette.
uniform sampler2D field;
in vec2 uv;
out vec4 light;

vec3 diffusion(float level) {
    vec2 d = (.43 * exp2(level)) / view;
    vec3 total = textureLod(field, uv+d, level).rgb + textureLod(field, uv-d, level).rgb
        + textureLod(field, uv+vec2(d.x,-d.y), level).rgb + textureLod(field, uv+vec2(-d.x,d.y), level).rgb;
    return total*.25;
}

vec3 expose() {
    vec3 bloom = .42*diffusion(1.44) + .32*diffusion(2.36)
        + .38*diffusion(3.36) + .41*diffusion(4.9) + .55*diffusion(6.5);
    return diffusion(0.)*.86 + bloom*1.23;
}

float flare(vec2 p, float span, float width) {
    float x = abs(p.x) / span;
    float y = p.y * 1080. / width;
    float attenuation = (1. - smoothstep(.18,1.,x)) / (1. + 15.*x);
    return attenuation*(.77*bell(y) + .155*bell(y/3.) + .045*bell(y/9.));
}

vec3 glints(vec2 p) {
    float a = 2.1 + t*1.32 + angle;
    vec2 radial = 1.022 * radius * heading(a);
    vec3 sum = vec3(0.);
    for (int i = 0; i < 2; i++) {
        vec2 d = p - (i == 0 ? radial : -radial);
        if (dot(d,d) > .12) continue;
        vec2 q = rotate(d,-angle-.12);
        float strength = power*(1.-cut)*(.79 + .58*sin(5.*t + float(i)*2.));
        vec3 color = i == 0 ? vec3(1.,.415,.076) : vec3(.085,.42,1.);
        float rays = 2.8*flare(q,.178,.82) + 1.2*flare(rotate(d,-angle),.33,2.);
        rays += 1.8*flare(q.yx,.089,.72) + .45*flare(rotate(q,.7854),.059,.75);
        float glow = .62*bell(length(d)/.017) + .14*bell(length(d)/.057);
        sum += color*strength*(rays + glow);
    }
    return sum;
}

vec3 flash(vec2 p) {
    float thin = bell((t-5.293)/.11);
    float birth = bell((t-5.753)/.091);
    float echo = bell((t-6.515)/.267);
    float amp = 1.39*bell((t-1.21)/.096) + 2.5*thin + 9.*birth + 1.8*echo;
    if (amp < .002) return vec3(0.);
    vec3 c = mix(vec3(1.,.64,.25),vec3(.28,.60,1.),min(1.,birth*1.94+echo*.87));
    vec2 q = rotate(p,-.04*echo);
    float span = .21+.57*thin+.66*birth+.12*echo;
    float rays = flare(q,span,1.)+.68*flare(q.yx,span*.5,.8);
    vec2 b = rotate(q,.7854);
    rays += .18*(flare(b,span*.33,.66) + flare(b.yx,span*.33,.66));
    rays += .33*flare(p,.28+.71*birth+.31*echo,3.5)+.11*flare(p.yx,.16+.37*birth,11.);
    float aura = .097*bell(length(p)/.045) + .014*bell(length(p)/.18);
    return c*amp*(rays+aura);
}

vec3 sky(vec2 p) {
    float d = length(p);
    float falloff = clamp(1.28 - 1.2*dot(p,p),0.,1.);
    vec2 q = rotate(p,-angle);
    vec3 haze = mix(vec3(.0025,.015,.047),vec3(.057,.009,.004),clamp(power+.5*q.x,0.,1.));
    haze *= bell(d/.34);
    haze += vec3(.001,.005,.019)*bell((q.y-.05)/.28)*bell(d/.85);
    haze += vec3(.014,.002,.012)*bell((q.y+.12)/.22)*bell((q.x-.28)/.46);
    if (radius > .0001) {
        float k = d / radius;
        vec3 penumbra = mix(vec3(.006,.1,.26),vec3(.23,.041,.002),smoothstep(-.9,.3,q.x/radius));
        haze += penumbra*(.12*bell((k-1.)/.62) + .056*bell(q.y/.15)*bell(q.x/.67))*power;
        haze *= smoothstep(.988,1.011,k);
    }
    haze += vec3(.007,.045,.105)*bell((t-5.89)/.28)*bell(d/.62);
    haze += vec3(.023,.014,.053)*bell((t-2.22)/.55)*bell(d/.41);
    haze += vec3(.105,.048,.013)*bell((t-6.33)/.38)*bell((d-.28)/.14);
    float night = 1.-smoothstep(4.84,5.46,t)*(1.-smoothstep(5.54,5.84,t));
    return .76*haze*falloff*night;
}

void main() {
    vec2 p = (uv-.5)*vec2(view.x/view.y,1.) - centre;
    vec3 flux = expose() + sky(p) + flash(p);
    if (power > .001 && radius > .001) flux += glints(p);
    vec3 rgb = pow(max(vec3(0.),1.-exp(-flux)),vec3(.663));
    light = vec4(rgb,1.);
}
