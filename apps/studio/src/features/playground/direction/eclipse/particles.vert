// Eclipse study, orbit.py and movement.py (c) 2026 zhangjiadi225, MIT.
// Only the seven controls per filament are stored. All points are evaluated
// analytically, so a seek back to a frame recreates the same knot of dust.
layout(location=0) in vec4 track; // orbit, spread, intensity, initial angle
layout(location=1) in vec3 bias;  // radial and vertical offsets, speed
layout(location=2) in vec2 anchor; // projected point on the actual wing
uniform int layer;
out vec3 energy;

const vec3 honey = vec3(1.,.415,.076);
const vec3 ice = vec3(.063,.41,1.);

vec3 random3(uint id) {
    uvec3 n = id * uvec3(3571, 5417, 6949) + uvec3(31, 233, 1877);
    n = (n ^ (n >> 16)) * 2246822519u;
    n = (n ^ (n >> 13)) * 3266489917u;
    return vec3(n ^ (n >> 16)) / 4294967296.;
}

vec2 normalPair(vec2 s) {
    return sqrt(-2. * log(max(.000001, s.x))) * heading(tau * s.y);
}

// A near stream crosses the shadow. Its far side bends up around the rim.
vec2 lens(float a, float r, float h) {
    vec2 p = heading(a) * r;
    float y = p.y * tilt + h;
    if (radius > .0002) {
        float tip = radius * (1. + .048 * sin(a + .4));
        float arc = sqrt(max(.00004, tip * tip - .61 * p.x * p.x)) - .33 * tip;
        y += smoothstep(0., .88, p.y / (radius + .0002)) * arc * bell(p.x / (1.28 * radius + .0001));
        y += .006 * smoothstep(0., .12, p.y) * (1. - cut);
    }
    return rotate(vec2(p.x * (1. - .163 * p.y), y), angle);
}

vec2 filament(vec3 grain) {
    float u = track.x, v = track.y;
    float k = float(gl_VertexID) / 262. - 1.;
    float a = track.w + (t - 3.12) * (3.93 - 2.32*u + .6*bias.z) + k*(.21 + .87*v) + 2.*edge + 1.04*seal;
    float l = pow(u, 1.84);
    vec2 jitter = normalPair(grain.xy);
    float s = 1.17 + 2.41*l + .052*sin(3.*a - 1.9*t) + .014*sin(12.*a + 4.9*v - 4.*t)
        + .019*sin(7.*a - 2.77*t + 3.*u) + .09*bias.x + .005*jitter.x*(.72 + v*2.)
        + .17*k*(.22 + l) + .864*(1. - smoothstep(2.1,3.27,t))*(.5 + k);
    float r = (radius*(1. - .61*cut)*s + (.223 + .434*u)*edge)*(1. - seal);
    r *= .9 + .1*smoothstep(2.34,3.65,t);
    float h = .017*bias.y*(.63 + .55*l) + .006*jitter.y*(.03 + pow(v,5.))
        + .025*l*sin(3.*a - 3.*t + u*4.7) + .004*sin(11.*a - 2.*t + l*8.);
    vec2 p = lens(a,r,h*(1. - cut));
    vec3 c = mix(honey, vec3(1.,.183,.036), smoothstep(.04,.41,u));
    c = mix(c, ice, smoothstep(.39,.76,u + .133*bias.x));
    c = mix(c, vec3(.13,.84,1.), .66*smoothstep(.8,1.,v));
    c = mix(c, vec3(1.,.72,.31), .63*(1. - smoothstep(0.,.25,u)));
    c = mix(c, vec3(1.,.87,.62), .8*cut);
    float rhythm = (.75 + .25*cos(7.*a + .5*t + u*5.))*(.68 + .32*sin(13.*a - 2.*t));
    float density = 1. + .8*cos(a - 1.2 + .53*t);
    float lum = (.025 + 1.56*pow(track.z,4.)) * pow(max(0.,1.-k*k),1.29)*rhythm*(.55 + 2.4*pow(grain.z,5.));
    lum *= power * 2.27*(.55 + .44*density)*(1.18 - .69*u)*(.93 - .68*cut)*(1. - smoothstep(.68,1.22,abs(p.x)));
    energy = c * lum;
    return p;
}

vec2 dust(vec3 g, vec3 f) {
    vec2 spread = normalPair(f.xy);
    float a = g.x*tau + (t-3.4)*(2.45-1.33*g.y) + edge;
    float r = (.23 + g.y*.49 + .064*spread.x) * (.34 + .66*smoothstep(2.1,3.27,t)) * (1.-seal);
    float h = (.058*spread.y + .03*sin(a*2. + t*3.))*(1.-cut);
    vec2 p = lens(a,r,h);
    float lum = (.036 + 1.71*pow(g.z,16.))*(.47 + .31*sin(t*6. + 11.*spread.x))*power;
    lum *= (1.-cut)*(1.-smoothstep(.46,.83,abs(p.x)))*smoothstep(.13,.24,r);
    energy = mix(honey,vec3(.039,.33,1.),smoothstep(.15,.8,g.y)) * lum;
    return p;
}

vec2 photons(vec3 g, vec3 f, float group) {
    float k = floor(group*6.);
    float a = g.x*tau + (3.32 + .23*k)*t;
    float glow = 1. + .39*sin(3.*a-4.*t) + .2*cos(7.*a-t*6.) + .08*sin(25.*a-t*9.);
    float wave = .55*sin(a*6.-t*3.4+k*1.4) + .28*cos(a*11.-t*2.54) + .2*sin(21.*a+1.3*k-t*5.28);
    float n = normalPair(f.xy).x;
    float band = pow(g.z,6.);
    float off = (.007 + .057*pow(g.y,4.))*n + .01*wave;
    off += band*(.49 + .32*wave + .09*cos(a*2.-t*4.) - .024*n)*(.7 + .33*cos(a+.7));
    float r = radius*(1.004 + abs(off) + .005*sin(4.*a-4.*t));
    vec3 c = mix(vec3(1.,.275,.033), vec3(.034,.38,1.), smoothstep(.08,.84,sin(a-.73-t*.45)));
    c = mix(c, vec3(1.,.71,.22), (1.-smoothstep(0.,.065,abs(off)))*.69);
    c = mix(c, vec3(1.,.85,.62), cut);
    float lum = (.044 + .255*f.z*f.z + .81*pow(random3(uint(gl_VertexID)+1509u).x,12.))*glow*(1.-.81*pow(g.z,3.));
    lum *= power*1.63*smoothstep(.005,.067,radius)*(.49 + .82*(1.-smoothstep(-.95,.14,cos(a+1.2*t))));
    energy = c * lum;
    return rotate(heading(a)*vec2(r,r*(1.-.14*edge)),angle);
}

// Forward cap of the blast and the longer, faster sparks ahead of it.
vec2 blast(vec3 g, vec3 f) {
    float dt = max(t - 5.652, 0.);
    float shell = 1. - exp(-3.26*dt);
    float amp = smoothstep(5.648,5.746,t)*(1.-smoothstep(5.96,6.697,t));
    if (layer == 3) {
        float a = g.x*tau + .2*shell;
        float r = 1.035*shell*(.98 + .017*normalPair(f.xy).x + .016*sin(a*7.+t*8.) + .055*pow(g.y,5.));
        float belt = (.086+1.24*pow(g.z,7.))*(.53+.45*cos(8.*a-6.*t))*(.18+.82*shell);
        energy = mix(vec3(.24,.67,1.),vec3(1.,.54,.12),smoothstep(.15,.65,dt))*amp*belt;
        return rotate(heading(a)*r*vec2(1.,.72+.028*sin(a*5.)+.055*g.z*g.z*g.z),.05);
    }
    float k = float(gl_VertexID%60)/59.;
    float a = g.x*tau + .27*shell + .06*g.z;
    float r = shell*(.06+pow(g.y,.48))*(1.+.5*pow(g.z,7.));
    float lum = amp*(.021+pow(.76+.24*f.y,12.)*3.)*(.34+.55*g.z)*(1.-k)*(1.-k)*1.52;
    energy = lum*mix(vec3(.048,.25,1.),vec3(1.,.72,.31),min(1.,dt+.5*f.x*f.x));
    return heading(a)*r*vec2(1.,.87)*(1.-.14*k*(.42+.9*g.z));
}

// Fine dust folds into a pair of fans behind the returning wings.
vec2 fan(vec3 g, vec3 f) {
    float dt = max(t-5.652,0.);
    float outwards = clamp((t-5.64)/1.28,0.,1.);
    float q = 1.-pow(max(0.,1.-outwards),3.);
    float amp = smoothstep(5.648,5.746,t)*(1.-smoothstep(6.29,7.77,t));
    float a = tau*g.x;
    float bend = sin(5.*a-2.*q)*.047+sin(2.*a)*.31;
    float phi = a+min(1.,dt*2.)*bend-.45*(1.-q);
    float reach = (.056+.59*pow(g.y,.78)+.005*normalPair(f.xy).x+.113*f.z*f.z+pow(f.z,8.)*dt*.32)*q;
    float form = 1.+sin(a*8.+9.*g.z)*.035;
    float width = .31+.48*smoothstep(.025,.74,abs(cos(a)));
    vec3 c = mix(vec3(.041,.38,1.),honey,smoothstep(.14,.73,f.z+.16*sin(a*4.)-.15));
    float lum = (.021+.49*pow(g.z,10.))*(.55+.45*cos(8.*a-3.*t+2.*g.y));
    lum *= min(1.,1.41-g.y*g.y*g.y)*(.48+.38*abs(cos(a)))*(.60+.4*q);
    energy = c*lum*amp;
    return heading(phi)*vec2(1.,width)*form*reach;
}

vec2 stars(vec3 g, vec3 f) {
    float u = t*tau/9.;
    float z = pow(f.x,2.85);
    float a = g.x*tau+.035*sin(2.*u+g.z*tau)+.11*z*cos(u+7.*f.y);
    vec2 p = heading(a)*sqrt(g.y)*1.12+vec2(.034*cos(u),.085*sin(u))*z-centre;
    float d = max(length(p),.012);
    float drag = smoothstep(1.55,3.71,t)*(1.-edge)*pow(radius/(d+.034),1.54);
    float r = .5*(sqrt(d*d+4.*radius*radius)+d);
    r += .16*smoothstep(5.63,6.47,t)*(1.-smoothstep(6.47,8.73,t))*(.41+z);
    float light = (.007+.57*pow(g.z,15.))*(.47+.32*sin(f.y*51.+u*3.))*(.37+.72*z);
    light *= (.6+.86*bell((t-5.92)/.35))*(1.-.83*edge*(1.-smoothstep(5.56,5.95,t)));
    if (f.x > .994) {
        gl_PointSize = max(2.,view.y*.009);
        light *= 4.*smoothstep(.39,.95,r);
    }
    energy = mix(vec3(.19,.53,1.),vec3(1.,.56,.26),smoothstep(.46,.94,f.y))*light;
    return rotate(p/d,.081*drag+.33*bell((t-2.69)/1.15)*bell(d/.54))*r;
}

// Each sample of the wing releases a group of sparks, each with a short
// analytic history. They follow the same deflection as the distant disc.
vec2 scales(vec3 g, vec3 f) {
    float k = float(gl_VertexID%64) / 63.;
    float time = t - .22*k;
    vec2 jitter = normalPair(g.xy);
    vec2 wing = anchor + jitter*.021;
    float a = atan(wing.y,wing.x);
    float d = min(1.,length(wing)/.72);
    float lum = (.042+2.*pow(g.z,5.))*pow(max(0.,1.-k),1.6)*(.56+3.7*bell(k/.035));
    if (gl_VertexID%64 < 2) {
        bool core = gl_VertexID%64 == 0;
        gl_PointSize = max(2.,(core ? .0033 : .011)*view.y);
        lum *= core ? 1.24 : .048;
    }
    vec3 gold = vec3(1.,.64,.21);
    vec3 c = mix(vec3(.26,.095,1.),vec3(.12,.56,1.),smoothstep(.27,.58,d));
    c = mix(c,gold,smoothstep(.46,.99,d+.29*f.y));
    if (t < 4.) {
        float born = 1.045+1.15*(1.-d)+.18*f.x+.074*sin(15.*wing.y+6.*wing.x);
        float u = smoothstep(born,born+1.17+.39*d,time);
        float spin = u*(2.38+1.2*clamp((time-1.45)/1.7,0.,1.)+.3*d+.08*f.x);
        float bend = smoothstep(.32,1.,u);
        float drift = smoothstep(0.,.47,u)*(1.-smoothstep(.56,1.,u));
        float stream = (.3+d*.68)*.74+f.y*.25;
        float phi = a+spin+bend*bend*(3.65*(time-2.9)*(1.61-stream)+f.y*.22+pow(f.z,5.)*2.);
        float r = mix(length(wing),.18+.265*stream*stream+.045*pow(f.z,6.),u)+.10*drift*stream;
        vec2 scattered = rotate(wing,spin)+.16*drift*heading(a+spin);
        vec2 p = mix(scattered,lens(phi,r,.023*jitter.y),smoothstep(.005,.98,u));
        p.y += (.022*jitter.x+.024*sin(wing.x*16.+time*6.))*drift;
        p *= vec2(1.)-vec2(.074,.242)*smoothstep(.995,1.69,time)*(1.-smoothstep(1.82,2.65,time));
        float lift = bell((time-1.15-d*.38)/.124);
        float intensity = smoothstep(born-.15,born+.19,time)*(1.-smoothstep(2.36,3.21,t));
        vec3 moving = mix(c, mix(vec3(1.,.28,.05),ice,smoothstep(.53,.97,stream)),u*.84);
        moving = mix(moving,ice,.51*smoothstep(.2,.86,f.x));
        energy = mix(moving,vec3(1.,.9,.82),f.z*f.z*.61)*lum*(intensity+lift*.17);
        return p;
    }
    float lag = .236*d+.121*pow(f.y,4.);
    float u = smoothstep(5.605+lag,5.605+lag+.61+.21*f.z,time);
    float spring = smoothstep(5.6,5.915+lag*.34,time)*(1.-smoothstep(5.9+lag,6.58+lag,time));
    float phi = a-.65*spring+.29*sin(d*7.+time)*spring;
    float reach = (.042+.37*d+.15*f.y)*spring;
    float fire = bell((time-6.369-d*.57)/.122);
    float birth = bell((time-5.956-d*.68)/.184);
    wing *= vec2(.93-.23*bell((time-6.52)/.31),.94-.19*bell((time-6.36)/.28));
    vec2 p = u*rotate(wing,-.45*(1.-u)) + heading(phi)*reach*(1.-.76*u) + .042*sin(3.14159*u)*jitter;
    float fade = .72*(1.-smoothstep(.8,1.,u))+.28*(1.-smoothstep(6.49,7.1,t));
    vec3 warm = mix(c,gold,min(1.,.48+birth+.49*fire));
    energy = mix(ice,warm,smoothstep(5.75,6.15,t))*lum*(.55+2.13*birth+.93*fire);
    energy *= smoothstep(5.68,5.96,time)*fade;
    return p;
}

void main() {
    gl_PointSize = 2.;
    uint id = uint(gl_VertexID) + uint(gl_InstanceID)*525u;
    if (layer == 4) id = uint(gl_VertexID/60)+2847u;
    if (layer == 5) id = uint(gl_VertexID/64 + gl_InstanceID*24)+5703u;
    vec3 g = random3(id);
    vec3 f = random3(id+31897u);
    vec2 p;
    if (layer == 0) p = filament(g);
    else if (layer == 1) p = dust(g,f);
    else if (layer == 2) p = photons(g,f,random3(id+51517u).x);
    else if (layer == 5) p = scales(g,f);
    else if (layer == 6) p = fan(g,f);
    else if (layer == 7) p = stars(g,f);
    else p = blast(g,f);
    gl_Position = vec4(2.*(p + centre)*vec2(view.y/view.x,1.),0.,1.);
    float scale = view.y/1080.;
    energy *= gl_PointSize > 2. ? 1. : scale*scale;
}
