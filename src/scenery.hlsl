// Lunokray - a northern fjord. Distances are in display-height units.
cbuffer Globals : register(b0) {
    float2 size;
    float seconds;
    float palette;
};

float4 vertex(uint id : SV_VertexID) : SV_Position {
    float2 p = float2((id << 1) & 2, id & 2);
    return float4(p * float2(2.,-2.) + float2(-1.,1.),0.,1.);
}

float sq(float x) { return x*x; }
float gauss(float x) { return exp2(-x*x); }
float hash1(float x) {
    float a=frac(x*.1031);
    a*=a+33.33;
    return frac(a*(a+a));
}
float hash2(float2 p) {
    float3 q=frac(p.xyx*float3(.1031,.1030,.0973));
    q+=dot(q,q.yzx+33.33);
    return frac((q.x+q.y)*q.z);
}
float noise1(float x) {
    float a=floor(x), b=frac(x);
    return lerp(hash1(a),hash1(a+1.),b*b*(3.-2.*b));
}
float noise2(float2 uv) {
    float2 g=floor(uv), f=frac(uv);
    f=f*f*(3.-2.*f);
    return lerp(lerp(hash2(g),hash2(g+float2(1.,0.)),f.x),
                lerp(hash2(g+float2(0.,1.)),hash2(g+float2(1.,1.)),f.x),f.y);
}
float3 tint(float3 polar,float3 sunset,float3 deep) {
    return palette<.5 ? polar : palette<1.5 ? sunset : deep;
}
float starfield(float2 p,float t) {
    float2 cell=p*24.;
    float2 grid=floor(cell);
    float2 offset=float2(hash2(grid+13.),hash2(grid+23.))*.8+.1;
    float2 delta=(frac(cell)-offset)*(size.y/24.);
    float seed=hash2(grid+5.23);
    float twinkle=.82+.18*sin(14.*seed+1.4*t);
    float r=dot(delta,delta);
    float radius=max(.42,size.y*.0005)*(.85+.85*seed);
    return (.18+.7*seed)*twinkle*step(.74,seed)*
        (exp2(-r/sq(radius))+.075*exp2(-r/sq(radius*4.)));
}

// A curtain has a bright lower fold, fine parallel rays, a broad halo and
// a more distant violet crest. Its drift is continuous even at the edges.
float3 veil(float u,float y,float edge,float t,float depth,float3 base,float3 top) {
    float h=edge-y;
    float phase=u*1.35+.024*sin(u*8.5+t*1.2)+.012*sin(u*23.-.78*t);
    float ray=.57+.23*noise1(61.*phase+.27*t)+.18*noise1(187.*phase-.56*t)
         +.09*noise1(489.*phase+.32*t);
    float opening=.62+.24*sin(u*6.4+.6*t)+.11*sin(u*13.+1.9*t)+.075*sin(u*26.-t);
    float vertical=.075+depth*(.035+.19*opening);
    float fade=smoothstep(-.032,.04,h)*exp2(-max(h,0.)/vertical*1.85);
    float core=gauss(h/.026);
    float halo=gauss(h/.104);
    float3 color=lerp(base,top,saturate(h/(.15+.07*depth)));
    return (color*fade*(ray*1.55-.38)+base*(.328*core+.224*halo+.082*gauss(h/.008)))*(.33+.94*opening);
}
float3 sky(float2 p,float t) {
    float x=p.x,y=p.y;
    float3 zenith=tint(float3(.009,.025,.089),float3(.12,.06,.207),float3(.016,.022,.045));
    float3 horizon=tint(float3(.018,.19,.441),float3(.97,.364,.24),float3(.105,.18,.34));
    float3 air=tint(float3(.225,.576,.723),float3(.19,.42,.245),float3(.11,.21,.33));
    float3 color=lerp(zenith,horizon,smoothstep(-.055,.79,y));
    color+=air*gauss((y-.69)*7.4)*(.46+.42*gauss((x-.59)*3.3));
    float3 tail=tint(float3(.164,.175,.589),float3(.51,.13,.36),float3(.075,.134,.34));
    float3 aqua=tint(float3(.036,.774,.548),float3(.89,.26,.092),float3(.064,.207,.406));
    float3 blue=tint(float3(.006,.286,.63),float3(.41,.146,.49),float3(.044,.094,.226));
    float3 violet=tint(float3(.214,.1,.414),float3(.32,.08,.23),float3(.089,.11,.217));
    color+=tail*gauss((x-.37+.11*sin(t*.4))*3.8)*gauss((y-.26)*4.)*.44;

    // Bend upper parts of the streamers towards a common vanishing point.
    float u=.47+(x-.47)*(1.23-.54*y)+(.47-y)*.34+.012*sin(6.3*y+.52*t);
    float edge=.26+.155*cos(5.5*u-.38+.37*sin(.8*t))+.09*sin(8.7*u+.76*t)
        +.031*sin(18.9*u-1.11*t)+.02*sin(31.*u+.44*t);
    color+=veil(u,y,edge,t,1.3,blue,violet)*.81;
    float v=.56+(x-.56)*(1.32-.59*y)+(.5-y)*.21+.014*sin(7.*y+t*.44);
    float fold=.4+.14*cos(6.35*v-.54+.35*cos(.82*t))+.057*sin(12.1*v+.72*t)
        +.021*cos(22.*v-1.07*t)+.009*sin(35.*v+t*.72)+.046*sin(.56*t);
    float3 glow=lerp(aqua,tail,sq(sin(4.5*v+.4*t))*.29);
    color+=veil(v,y,fold,t+.7,1.08,glow,blue);
    float w=.56+(x-.56)*(1.45-.77*y)+(.48-y)*.09;
    float foot=.536+.072*cos(7.7*w+.9+.67*sin(t*.64))+.031*sin(13.45*w+.93*t)
        +.012*sin(28.7*w+t*.44);
    color+=veil(w,y,foot,t*.74+.31,.42,lerp(aqua,blue,.53),tail)*.44;
    return color;
}

float ridge(float x,float phase) {
    float f=x*4.3+phase;
    return noise1(f)+.38*noise1(f*2.83)+.175*noise1(f*6.29)+.083*noise1(f*13.7)
            +.037*noise1(f*32.1)+.018*noise1(f*66.14);
}
float peaks(float x) {
    float a=abs(x-.64), b=abs(x-.376);
    float summit=max(
        max(.144-a*1.22,.11-abs(x-.691)*1.01),
        max(.089-b*.93,.12-abs(x-.753)*1.38));
    summit=max(summit,max(.112-abs(x-.612)*1.12,.069-abs(x-.432)*1.09));
    float shoulders=.042*ridge(x*2.35,8.36)+.019*ridge(x*7.7,12.58)+.007*ridge(x*21.5,26.8);
    return .733-shoulders-max(.012,summit);
}
float spires(float u) {
    float v=floor(u);
    float r=hash1(v+59.82);
    float tent=saturate(1.-abs(frac(u)-.5)*2.);
    return tent*(.16+.84*r*r);
}
float trees(float x) {
    return max(spires(x*242.1),.76*spires(x*357.+21.5));
}
float3 mountains(float2 p,float3 color) {
    float x=p.x,y=p.y;
    if(y<.275)return color;
    float slope=abs(x-.53);
    float h1=.743-.119*slope-.095*ridge(x,1.2)-.018*ridge(x*4.1,13.);
    float h2=.753-.035*slope-.045*ridge(x,6.51)-.05*gauss((x-.88)*10.)-.006*ridge(x*7.6,11.74);
    float h3=.833-.423*abs(x-.446)-.061*ridge(x,13.07)-.0045*trees(x+6.);
    float forest=trees(x)*smoothstep(.243,.544,slope);
    float h4=.905-.51*abs(x-.56)-.038*ridge(x,42.2)-forest*.031;
    float3 stone=tint(float3(.061,.185,.411),float3(.315,.112,.241),float3(.048,.104,.217));
    float3 ice=tint(float3(.285,.714,.948),float3(1.,.51,.313),float3(.27,.397,.681));
    float aa=1.2/size.y;
    float glow=.34+.65*gauss((x-.588)*3.9);
    float3 haze=ice*(glow*.23+gauss((y-.712)*29.)*.09);
    float3 farColor=stone*.92+haze;
    float3 middle=stone*.52+haze*.59;
    float3 nearColor=stone*(.205+.855*(y-h3))+haze*.197;
    color=lerp(color,farColor,smoothstep(-aa,aa,y-h1));
    float snow=peaks(x);
    if(y>snow-aa && y<h2+aa){
        float dy=y-.557;
        float center=lerp(.376,.64,smoothstep(.444,.55,x));
        center=lerp(center,.753,smoothstep(.695,.741,x));
        float offset=x-center;
        float channel=smoothstep(-.014,.014,offset)*2.-1.;
        float2 at=float2(x-dy*channel*.33,y);
        float spurs=noise2(at*float2(35.,34.));
        at.x+=.011*spurs+.0038*noise2(at*97.);
        float roughness=noise2(at*float2(185.,79.));
        float shelf=noise2(at*float2(86.,43.));
        float cracks=noise2(at*float2(449.,198.));
        float facet=roughness*.29+spurs*.19+shelf*.338+.18*cracks;
        float sun=.96-.64*smoothstep(-.012,.003,offset+.023*(spurs-.54)+dy*.21+.008*(shelf-.53));
        float edge=saturate(1.-(y-snow)*15.);
        float powder=smoothstep(.443,.536,facet+.225*edge-.108*(1.-sun)-max(y-.553,0.)*4.1);
        float3 rock=stone*(.36+.84*facet+.23*sun)+haze*.43;
        float3 frost=ice*(.35+.47*edge+.51*facet)*sun+stone*.34;
        float3 peakColor=lerp(rock,frost,powder*.76);
        color=lerp(color,peakColor,smoothstep(-aa,aa,y-snow));
    }
    color=lerp(color,middle,smoothstep(-aa,aa,y-h2));
    color=lerp(color,nearColor,smoothstep(-aa,aa,y-h3));
    return lerp(color,stone*.094,smoothstep(-aa,aa,y-h4));
}

// Snow is evaluated in screen-height units. Each flake moves continuously
// with its own cell. A generous border keeps the soft kernels inside it.
float3 snow_seed(float2 cell) {
    float3 q=frac(cell.xyx*float3(.1031,.1030,.0973));
    q+=dot(q,q.yxz+33.33);
    return frac((q.xxy+q.yzz)*q.zyx);
}
float flurries(float2 p, float t, float height, float grid, float speed,
               float radius, float wind, float phase, float focus) {
    float travel=t*speed;
    float2 shift=float2(.34*travel+wind*speed,travel);
    float2 cellPos=(p-shift)*grid+phase;
    float2 cell=floor(cellPos);
    float3 seed=snow_seed(frac(cell/256.)*256.);
    float drift=t*(.65+.54*seed.z)+seed.y*12.+phase;
    float2 swirl=float2(.11*sin(drift),.054*cos(drift*.81));
    float2 d=(frac(cellPos)-.5-(seed.xy-.5)*.51-swirl)/grid;
    d.x-=d.y*.11;
    d.y*=.86;
    float base=radius*(.54+.81*seed.z);
    float width=max(.52/height,base);
    float k=dot(d,d)/(width*width);
    float light=(.44+.56*seed.x)*(.90+.10*cos(drift));
    float coverage=saturate(base/width);
    return light*coverage*(exp2(-k*focus)+.13*exp2(-k*.24));
}
float4 snowfall(float2 uv, float aspect, float t, float height) {
    float2 p=float2((uv.x-.5)*aspect,uv.y);
    float wind=.48*sin(.43*t)+.112*sin(1.07*t+.8)+.22*sin(.29*t+1.4);
    float alpha=.46*flurries(p,t,height,25.0,.049,.00069,wind,9.43,1.08)
               +.70*flurries(p,t,height,16.3,.076,.00105,wind,17.4,1.05)
               +.77*flurries(p,t,height,10.6,.105,.00159,wind,51.2,.96)
               +.68*flurries(p,t,height,6.65,.149,.00236,wind,44.5,.87)
               +.42*flurries(p,t,height,3.54,.191,.00426,wind,34.4,.74);
    alpha=saturate(alpha);
    return float4(float3(.865,.933,1.)*alpha,alpha);
}
// Same premultiplied snowfall for a transparent layer over local files.
float4 snow_pixel(float4 pos:SV_Position):SV_Target {
    return snowfall(pos.xy/size,size.x/size.y,seconds,size.y);
}

float4 fjord(float4 pos) {
    float2 uv=pos.xy/size;
    float aspect=size.x/size.y;
    float span=clamp(aspect*.5625,.56,1.34);
    float x=.5+(uv.x-.5)*span;
    float t=seconds*.15;
    float lake=.743;
    float water=uv.y-lake;
    float wave=0.;
    float2 p=float2(x,uv.y);
    if(water>0.) {
        float z=sqrt(water+.01)-.1;
        float2 delta=float2(x*(48.-117.*water),z*415.);
        float a=noise2(delta*.52+float2(.7*t,-2.14*t))-.5;
        float b=noise2(delta*1.14+float2(.45*t,1.94*t))-.5;
        float c=noise2(delta*2.52+float2(-.37*t,3.8*t))-.5;
        wave=a+b*.65+c*.31;
        p.y=lake-water*2.05+wave*(water+.02)*.21;
        p.x+=wave*(water+.01)*.086;
    }
    float3 color=sky(p,t);
    if(water<=0.) {
        float stars=starfield(float2(uv.x*aspect,uv.y),t);
        color+=float3(.78,.89,1.)*stars*(1.-smoothstep(.15,.55,p.y))*.68;
        float2 m=float2((x-.5-.264*min(span,1.))*aspect/span,p.y-.162);
        float halo=gauss(length(m)*12.);
        float moon=1.-smoothstep(.015-1./size.y,.015+1./size.y,length(m));
        float cut=smoothstep(.014-1./size.y,.014+1./size.y,length(m+float2(.005,.0076)));
        color+=float3(.053,.081,.132)*halo+float3(.74,.816,.853)*moon*cut;
    }
    color=mountains(p,color);
    color+=tint(float3(.025,.19,.285),float3(.29,.108,.053),float3(.031,.077,.14))*
        gauss((p.y-.724)*67.)*gauss((p.x-.494)*11.);
    if(water>0.) {
        float3 waterbase=tint(float3(.013,.06,.144),float3(.111,.04,.13),float3(.011,.026,.057));
        color=lerp(waterbase,color,(.739+wave*.219)*exp2(-4.64*water));
        color+=float3(.036,.047,.061)*wave*smoothstep(0.,.03,water);
    }
    float vignette=1.-.494*dot(uv-.5,uv-.5);
    float3 hdr=max(0.,color*vignette);
    color=min(hdr,.65)+.35*(1.-exp2(-max(hdr-.65,0.)*4.12));
    float dither=frac(52.982*.999*frac(dot(pos.xy,float2(.06711056,.00583715))))-.5;
    return float4(saturate(color+dither/255.),1.);
}


// Snowbound chalet. World coordinates are centered horizontally, with +y down.
float3 polar_night(float2 p, float t, float aa, float correction) {
    float x=p.x, y=p.y;
    float3 color=lerp(float3(.018,.043,.114),float3(.254,.388,.598),
                        smoothstep(-.075,.678,y));
    float2 m=float2((x+.217)*correction,y-.208);
    float r=length(m);
    // Moonlit high haze and long, wispy clouds.
    float2 q=float2(x-.006*t,y+.035*x);
    float mist=noise2(q*float2(2.9,9.)+15.2);
    float clouds=.62*mist+.24*noise2(q*float2(5.3,25.7)+mist*.95)
               +.14*noise2(q*float2(12.,57.)+mist*1.72);
    float veil=smoothstep(.38,.79,clouds);
    float beam=gauss(r*3.1);
    color+=float3(.039,.071,.122)*gauss((y-.38-.057*x)*9.)*(.46+.54*mist);
    color+=float3(.09,.17,.248)*beam+float3(.25,.292,.315)*gauss(r*9.7)
            +float3(.116,.124,.144)*gauss((y-.512)*10.);
    color+=float3(.64,.77,1.)*starfield(float2(x,y),t*.28)
          *(1.-smoothstep(.16,.465,y))*(1.-veil)*.65;
    float moon=1.-smoothstep(.033-aa,.033+aa,r);
    if(r<.035) {
        float detail=noise2(m*116.+4.)*.42+noise2(m*53.+14.)*.38+noise2(m*354.)*.20;
        float3 ice=float3(.932,.985,1.)-float3(.153,.09,.055)*
                   smoothstep(.44,.677,detail)*(1.-smoothstep(.024,.033,r));
        color=lerp(color,ice,moon);
    }
    color+=float3(.059,.070,.077)*gauss((r-.032)*46.);
    color=lerp(color,float3(.278,.399,.568)+float3(.17,.18,.19)*beam,
               veil*(.14+.27*smoothstep(.08,.51,y)));
    return color;
}

float3 winter_range(float2 p, float aa, float3 color) {
    float x=p.x, y=p.y;
    float3 ice=float3(.501,.661,.843);
    float3 stone=float3(.087,.154,.302);
    float spine=max(max(.227-abs(x+.474)*.88,.153-abs(x+.355)*.91),
                    max(.121-abs(x+.285)*1.28,.162-abs(x+.614)*1.06));
    spine=max(spine,max(.176-abs(x-.355)*.84,.151-abs(x-.431)*.81));
    spine=max(spine,max(.097-abs(x-.094)*.85,.108-abs(x-.236)*1.22));
    spine=max(spine,max(.18-abs(x-.736)*.511,.147-abs(x+.852)*.46));
    float top=.621-max(.031,spine)-.052*ridge(x*1.58,20.3)
                      -.018*ridge(x*5.34,6.52)-.006*ridge(x*18.73,3.8);
    float d=y-top;
    if(d>-aa && y<.677) {
        float facing=lerp(-1.,1.,smoothstep(-.12,.16,x));
        float peak=lerp(-.474,-.355,smoothstep(-.411,-.343,x));
        peak=lerp(peak,.094,smoothstep(-.305,.03,x));
        peak=lerp(peak,.355,smoothstep(.12,.269,x));
        float offset=x-peak;
        float2 at=float2(x+.46*facing*(y-.45)-.009*sin(x*14.+y*4.8),y);
        float fold=noise2(at*float2(26.,17.));
        at.x+=.014*fold+.007*noise2(at*43.);
        float crags=noise2(at*float2(85.,39.))*.45
                   +noise2(at*float2(193.,78.))*.32
                   +noise2(at*float2(421.,214.))*.23;
        float lit=smoothstep(-.019,.021,-facing*offset+(fold-.43)*.078+(crags-.54)*.04);
        float powder=smoothstep(.48,.62,.28*fold+.72*crags+.136*lit+.203*gauss(d*28.)-d*1.43);
        float3 dark=stone+float3(.043,.085,.118)*(lit*.48+crags*.78);
        float3 snow=ice*(.36+.215*crags+.293*lit+.155*saturate(1.-d*14.));
        float3 mountain=lerp(dark,snow,powder*.94);
        mountain=lerp(mountain,float3(.311,.435,.627),
                      .65*smoothstep(.408,.613,y)+.082);
        color=lerp(color,mountain,smoothstep(-aa,aa,d));
    }
    return color;
}
float3 alpine_landscape(float2 p,float t,float aa,float correction) {
    float x=p.x,y=p.y;
    float3 color=polar_night(p,t,aa,correction);
    if(y>.245) {
        float farTop=.592-.088*ridge(x*1.06,22.17)-.021*ridge(x*4.85,4.52)
                      -.027*abs(x-.1);
        // Keep a second, paler ridge behind the main summits.
        float3 hazeColor=lerp(float3(.206,.317,.495),float3(.354,.486,.678),smoothstep(.42,.64,y));
        color=lerp(color,hazeColor,smoothstep(-aa,aa,y-farTop));
        color=winter_range(p,aa,color);
        float haze=gauss((x+.116)*3.1);
        float forestA=.683-abs(x+.055)*.125-.06*ridge(x*.93,19.7)-.011*trees(x+4.);
        float forestB=.722-abs(x-.05)*.152-.073*ridge(x*.81,15.3)-.021*trees(x*.68+1.);
        float forestC=.78-abs(x-.139)*.194-.065*ridge(x*.97,28.2)-.033*trees(x*.4);
        float3 air=float3(.167,.23,.345)*haze;
        color=lerp(color,float3(.062,.134,.257)+air*(.75+1.6*(y-forestA)),
                      smoothstep(-aa,aa,y-forestA));
        color=lerp(color,float3(.038,.087,.174)+air*(.54+1.1*(y-forestB)),
                      smoothstep(-aa,aa,y-forestB));
        color=lerp(color,float3(.022,.056,.12)+air*(.258+1.12*(y-forestC)),
                      smoothstep(-aa,aa,y-forestC));
    }
    return color;
}


// Snow settles on the upper surface of the boughs. Tiers bend with gravity
// and break into smaller sprays, with different lengths on either side.
float3 fir(float3 bg,float2 p,float x,float root,float height,float seed,float shade,float aa) {
    float2 q=(p-float2(x,root-height))/height;
    if(q.y<-.01 || q.y>1.085 || abs(q.x)>.289) return bg;
    float px=aa/height;
    float y=q.y;
    float lx=q.x+.013*sin(y*5.+seed*9.)*(1.-y);
    float side=seed+step(0.,lx)*3.54;
    float d=abs(lx);
    float lit=1.-.33*step(0.,-x*lx);
    float little=noise1(d*169.+side*5.);
    float stair=noise1(d*56.+side*8.15);
    float v=y-.454*d-.046*sin(8.*d)-.019*(stair-.5)-.011*(little-.5);
    float z=(v-.143*v*v)*(11.6+1.6*hash1(seed));
    z+=.36*hash1(side)+.16*sin(z*1.38+side);
    float id=floor(z);
    float local=frac(z);
    float rnd=hash1(id+side*7.7);
    float reach=(.026+max(0.,v)*.268)*(.72+.42*rnd);
    float a=d/max(.002,reach);
    float fray=noise1(d*245.+id*18.);
    float clusters=noise2(q*float2(28.,38.)+seed);
    float detail=noise2(q*float2(104.,128.)+side);
    float fold=local+.171*(fray-.5)+.193*(little-.5)+.19*(clusters-.5);
    float len=reach*(.42+.555*sin(3.14*local)+.08*(fray-.5));
    float edge=len-d+reach*(.154*(detail-.5)+.29*(clusters-.42));
    float foot=.846+.068*hash1(seed)+.20*d+.05*(stair-.38)+.031*(detail-.54);
    float cover=smoothstep(-px,px,min(edge,foot-y));
    float trunk=smoothstep(-px,px,(.002+.008*y)-d)*smoothstep(.105,.18,y)*(1.-smoothstep(.944,.978,y));
    float body=smoothstep(-px,px,min(.011+.103*y-d,.768+.09*stair+.045*(detail-.46)-y));
    float branch=max(body,cover)*smoothstep(-px,px,y-d*1.66);
    float mask=max(trunk,branch);
    float3 dark=float3(.012,.029,.074)*(.8+.55*y+.3*fray);
    float3 needles=dark+float3(.032,.068,.107)*(stair+.54*fray);
    float snow=smoothstep(.02,.165,fold)*(1.-smoothstep(.43,.617,fold));
    float tone=.34+.17*stair+.3*clusters+.17*detail+.15*rnd;
    float exposure=.25+.42*saturate(a)+.21*lit+.25*(1.-y);
    float3 white=float3(.576,.758,.972)*exposure*tone;
    float cap=snow*cover*saturate(.23+a*1.48+clusters*.47);
    cap=max(cap,.89*(1.-smoothstep(.02,.075,y)));
    float3 tree=lerp(needles,white,cap*lit)*shade;
    float spine=gauss(lx/(.007+.031*y));
    float tuft=saturate((noise1(y*41.)-.29)*1.8);
    tree=lerp(tree,dark+float3(.129,.197,.279)*tuft*clusters,spine*.74);
    tree+=float3(.162,.207,.267)*(1.-smoothstep(.012,.065,y))*shade;
    tree=lerp(tree,dark,trunk*smoothstep(.73,.89,y));
    float shadow=gauss((y-.956)*21.)*gauss((lx-.018)*6.51);
    float contact=gauss((y-.964)*57.)*gauss(d*13.9);
    bg*=1.-.326*shadow-.354*contact;
    bg+=float3(.046,.070,.104)*gauss((y-.994)*69.)*gauss((d-.11)*12.);
    return lerp(bg,tree,saturate(mask));
}
// The last step and the path share one anchor in landscape coordinates.
static const float2 threshold=float2(.179,.706);
static const float2 stepExtent=float2(.030,.0031);
static const float stepOffset=.010;

float3 hillside(float3 bg,float2 p,float aa,float porchY) {
    float x=p.x,y=p.y;
    float horizon=.702-.046*x-.017*cos(5.3*x+.7)-.013*noise1(x*8.5+13.);
    if(y<horizon-aa)return bg;
    float z=saturate((y-.698)*3.34);
    float ground=noise2(p*float2(12.,47.)+10.9)*.54
                +noise2(p*float2(27.,94.)+28.6)*.29
                +noise2(p*float2(68.,201.)+12.3)*.17;
    float grain=noise2(p*float2(356.,576.));
    float drift=.012*ground+.007*z*sin(11.*x+7.*y);
    float3 light=float3(.395,.524,.724);
    float3 shade=float3(.076,.158,.325);
    float3 snow=lerp(light,shade,.33+.63*z);
    snow+=float3(.11,.149,.181)*gauss((y-.748+.067*x-drift)*20.)*gauss((x+.38)*2.1);
    snow-=float3(.086,.091,.126)*gauss((y-.793+.042*sin(x*5.2)-drift)*28.);
    snow+=float3(.045,.054,.072)*gauss((y-.833+.067*sin(x*4.2)-drift)*32.);
    snow+=float3(.081,.091,.12)*gauss((y-.927+.057*sin(x*6.2)-drift)*19.);
    snow+=float3(.04,.053,.085)*(ground-.43)+float3(.017,.018,.02)*(grain-.45);
    // A short, straight landing joins the centre of the bottom tread.
    // Ease around a broad turn, then rejoin the winding foreground.
    float distanceFromStep=y-porchY;
    // The quartic eases to zero slope and curvature at the far end.
    float u=saturate((distanceFromStep-.002)/.109);
    float bend=u*u*(6.+u*(3.*u-8.));
    float approach=lerp(threshold.x,-.022,bend);
    float foreground=.187-.409*z-.114*sin(z*6.89);
    float path=lerp(approach,foreground,smoothstep(.071,.141,distanceFromStep));
    float verge=smoothstep(.002,.041,distanceFromStep);
    float width=lerp(stepExtent.x,.023+.142*z,verge)+.038*bend*(1.-bend);
    float tr=(x-path+verge*(.006+.022*z)*(ground-.5))/width;
    float cut=smoothstep(.74,1.15,abs(tr));
    float amount=smoothstep(-.004,0.,distanceFromStep);
    snow+=float3(.1,.137,.178)*(gauss((tr-.96)*10.)*.74+gauss((tr+.89)*7.)*.48)*amount;
    snow-=float3(.051,.071,.089)*gauss((tr+1.12)*8.)*amount;
    snow=lerp(snow,snow*.702+float3(.018,.036,.096)+.041*grain,(1.-cut)*amount);
    float sparkle=hash2(floor(p*size.y));
    snow+=.17*step(.996,sparkle)*smoothstep(.35,.68,ground);
    float sun=gauss((x-.205)*6.7)*gauss((y-.707)*17.);
    snow+=float3(.359,.151,.034)*sun*(.91+.41*ground);
    // Pool of amber light on the packed snow immediately below the door.
    float spill=gauss((x-threshold.x)*10.)*gauss((distanceFromStep-.009)*23.);
    snow+=float3(.166,.074,.026)*spill*(1.-cut)*amount;
    float shrubShadow=smoothstep(.11,.77,abs(x))*gauss((y-.931+.062*sin(x*8.6)-.071*ground)*18.);
    snow*=1.-.265*shrubShadow;
    snow*=.63+.37*gauss(x*1.78);
    return lerp(bg,snow,smoothstep(-aa,aa,y-horizon));
}
float3 woods(float3 c, float2 p,float aa) {
    if(p.y<.39)return c;
    float x=p.x;
    float root=.727-.041*x-.013*cos(x*6.)-.004*noise1(x*24.);
    float unit=floor(x*14.);
    float seed=hash1(unit+32.1);
    float3 b=fir(c,p,(unit+.45+.14*seed)/14.,root,.069+.089*seed,unit+.51,.84,aa);
    b=lerp(c,b,.63);
    unit=floor(x*7.15+.31);
    seed=hash1(unit+211.5);
    float height=.069+.202*seed*seed;
    return lerp(b,fir(b,p,(unit+.13+.08*seed)/7.15,root+.016,height,unit+31.71,.89,aa),.875);
}
static const float4 firSet[14] = {
    float4(-.281,.738,.242,4.2),float4(-.442,.793,.424,17.92),
    float4(-.58,.792,.348,21.6),float4(-.741,.859,.638,14.4),
    float4(-.918,.974,.746,1.57),float4(-.134,.704,.126,17.84),
    float4(.475,.746,.312,5.1),float4(.563,.795,.469,6.45),
    float4(.698,.824,.351,41.72),float4(.798,.93,.697,38.93),
    float4(-1.126,.815,.463,26.35),float4(-1.356,.912,.804,11.06),
    float4(1.075,.73,.495,12.86),float4(1.279,.869,.708,48.26)
};
float3 near_firs(float3 c,float2 p,float aa) {
    float x=p.x;
    int count=abs(x)>.92 ? 14:10;
    [loop] for(int i=0;i<count;i++) {
        float4 pine=firSet[i];
        if(abs(x-pine.x)<pine.z*.29) {
            float shade=1.18-.32*abs(pine.x);
            c=fir(c,p,pine.x,pine.y,pine.z,pine.w,shade,aa);
        }
    }
    return c;
}


// A timber chalet, lit only by its windows. q.y runs up from the foundation.
float box_mask(float2 q,float2 halfSize,float aa) {
    float2 diff=abs(q)-halfSize;
    return 1.-smoothstep(-aa,aa,max(diff.x,diff.y));
}
float3 warm_window(float3 c,float2 w,float2 extent,float light,float aa) {
    float2 q=abs(w)/extent;
    float halo=exp2(-dot(q,q)*.34);
    float3 amber=float3(.328,.121,.023)*light;
    c+=amber*halo;
    float sill=box_mask(w+float2(0.,extent.y+.0027),float2(extent.x+.004,.002),aa);
    float surround=box_mask(w,extent+.0027,aa);
    c=lerp(c,float3(.102,.054,.038),surround);
    float glass=box_mask(w,extent,aa);
    float panes=smoothstep(.00052,.0012+aa,min(abs(w.x),abs(w.y-.12*extent.y)));
    float3 flame=lerp(float3(1.,.51,.115),float3(1.09,.931,.537),
                      saturate(.59-.36*w.y/extent.y+.138*light));
    c=lerp(c,flame*light*(.42+.58*panes),glass);
    c=lerp(c,float3(.659,.585,.528)*light,sill);
    c+=amber*.54*halo;
    return c;
}

float3 chalet(float3 bg,float2 p,float t,float aa) {
    float2 q=(p-threshold)*float2(1.,-1.);
    float x=q.x,y=q.y;
    if(x<-.205 || x>.35 || y<-.149 || y>.407) return bg;
    // Rising smoke follows the same prevailing wind as the blowing snow.
    float h=y-.21;
    if(h>0.) {
        float2 at=float2((x-.063-h*.36)*51.,h*28.-t*.71);
        float n=noise2(at*.76)+.42*noise2(at*2.35);
        float u=x-.063-h*(.315+.103*sin(.6*t-9.*h))-.007*sin(h*58.-t*1.22)
                 -(.014+.1*h)*(n-.685);
        float opacity=gauss(u/(.007+h*.205))*(1.-smoothstep(.012,.183,h));
        bg=lerp(bg,float3(.647,.718,.848),opacity*(.225+.261*n));
    }
    float3 c=bg;
    float light=1.+.014*sin(t*2.35)+.022*sin(t*.71);
    float3 timber=float3(.176,.099,.086);
    float3 deep=float3(.042,.035,.063);
    float3 frost=float3(.52,.644,.838);
    float glow=gauss((x-.031)*8.2)*gauss((y-.039)*14.);
    c+=float3(.261,.082,.009)*glow*light;
    // Shadow under the eaves and snow drifts against the stone footing.
    float base=.074*max(0.,x-.078);
    float root=smoothstep(-.11,-.079,x)-smoothstep(.174,.211,x);
    c*=1.-.52*gauss((y-base)*60.)*root;
    float bottom=y-base;
    if(x>-.116 && x<.227 && y>-.022 && y<.23) {
        float height=.171-.905*abs(x);
        float front=min(.078-abs(x),height-y);
        float side=min(.188-x,min(x-.078,.103+.05*(x-.078)-y));
        float wall=smoothstep(-aa,aa,min(max(front,side),bottom+.002));
        float2 uv=float2(x,bottom);
        float sideFace=smoothstep(.077,.079,x);
        float logline=frac(bottom*151.);
        float pattern=noise2(uv*float2(55.,252.));
        float3 wood=timber*(.73+.474*pattern+.218*sin(logline*3.1));
        wood*=.66+.34*smoothstep(.03,.24,logline);
        wood*=1.-.45*sideFace;
        float beams=min(abs(abs(x)-.073),min(abs(x-.182),abs(abs(x)-.025)));
        wood=lerp(deep,wood,smoothstep(.002,.0035,beams));
        float warmth=gauss((y-.051)*19.)*gauss((x-.02)*8.3);
        wood+=float3(.314,.095,.006)*warmth*light;
        wood*=.34+.66*smoothstep(.002,.021,min(height-y+.012+sideFace,.095-bottom));
        c=lerp(c,wood,wall);
        float2 door=float2(x,y-.033);
        c=lerp(c,deep,box_mask(door,float2(.0157,.034),aa));
        c=lerp(c,timber*1.25,box_mask(door,float2(.0128,.032),aa));
        c=lerp(c,float3(.594,.303,.087),box_mask(door+float2(.008,0.),float2(.0017,.0017),aa));
        float2 win=float2(abs(x)-.047,y-.049);
        c=warm_window(c,win,float2(.0139,.018),light,aa);
        c=warm_window(c,float2(x,y-.113),float2(.0105,.0126),light*.96,aa);
        c=warm_window(c,float2(x,y-.048),float2(.0078,.0095),light*.839,aa);
        float2 bay=float2(abs(x-.1325)-.0235,bottom-.048);
        c=warm_window(c,bay,float2(.01,.016),light*.867,aa);

        // The chimney emerges behind the snow on the ridge.
        c=lerp(c,deep,box_mask(q-float2(.063,.188),float2(.0114,.024),aa));
        c=lerp(c,timber,box_mask(q-float2(.058,.188),float2(.005,.024),aa));
        c=lerp(c,deep,box_mask(q-float2(.063,.211),float2(.0145,.0035),aa));
        c=lerp(c,frost,box_mask(q-float2(.063,.216),float2(.0146,.0027),aa));
        float ripple=noise1(132.*x+41.8);
        float crown=.183+.046*clamp(x,0.,.109)-.915*max(max(-x,x-.109),0.)
                    +.0023*(ripple-.5);
        float edge=max(.094+.047*(x-.096),.181-.915*abs(x));
        float limit=min(x+.098,.206-x);
        float overhang=min(limit,crown-y);
        float planks=smoothstep(-aa,aa,min(overhang,y-edge+.020));
        c=lerp(c,deep,planks);
        float low=edge-.011-.002*ripple;
        float roofMask=smoothstep(-aa,aa,min(overhang,y-low));
        float roofShade=saturate((y-.091)*9.);
        float ridges=noise2(float2((x+y*1.07)*113.,y*16.));
        float3 roof=lerp(float3(.264,.367,.566),frost,roofShade);
        roof+=float3(.047,.063,.113)*ridges;
        roof+=.132*gauss((y-crown+.002)*335.);
        c=lerp(c,roof,roofMask);
        // Uneven snow lip on the roof and the dark timber bargeboards.
        float lip=smoothstep(-aa,aa,min(overhang,min(y-low,low+.011-y)));
        c=lerp(c,frost*(.89+.15*ripple),lip);
        float under=smoothstep(-aa,aa,min(limit,.0019-abs(y-edge+.017)));
        float bulbs=gauss((frac((x+.08)*72.)-.5)*8.8);
        c+=float3(1.,.577,.14)*under*bulbs*light*.814;
        float eave=gauss((y-edge+.018)*134.)*smoothstep(-.099,-.094,x)*(1.-smoothstep(.201,.207,x));
        c+=float3(.202,.063,.006)*eave;
        float step0=box_mask(q+float2(0.,.003),float2(.0235,.0044),aa);
        float step1=box_mask(q+float2(0.,stepOffset),stepExtent,aa);
        c=lerp(c,deep*.77+timber*.67,saturate(step0+step1));
        c+=float3(.401,.263,.15)*step0*smoothstep(-.003,0.,y);
        c+=float3(.358,.244,.124)*step1*smoothstep(-.011,-.008,y);
        float bankY=base+.004+.004*(noise1(x*58.2)+.4*noise1(x*207.));
        float banks=root*smoothstep(.021,.036,abs(x))*smoothstep(-aa,aa,bankY-y)
                  *smoothstep(-.018,-.003,y);
        c=lerp(c,float3(.335,.371,.507)+float3(.193,.124,.068)*gauss((bankY-y)*121.),banks);
    }
    float lamp=gauss((x-.045)*6.6)*gauss((y-.052)*11.8);
    c+=float3(.087,.029,.008)*lamp*light;
    return c;
}

float3 winter(float2 uv, float aspect, float t) {
    float span=clamp(aspect,.925,2.8);
    float2 p=float2((uv.x-.5)*span,uv.y);
    float aa=.87/size.y;
    float3 c=alpine_landscape(p,t,aa,aspect/span);
    c=woods(c,p,aa);
    // Invert the portrait scale for the tread's lower edge in world space.
    float cabinScale=clamp(span/aspect,1.,1.43);
    float porchY=threshold.y+(stepOffset+stepExtent.y)/cabinScale;
    c=hillside(c,p,aa,porchY);
    float2 cabin=p;
    cabin.y=threshold.y+(p.y-threshold.y)*cabinScale;
    c=chalet(c,cabin,t,aa);
    c=near_firs(c,p,aa);
    c*=1.-.59*dot(uv-.5,uv-.5);
    float dither=frac(52.982*.999*frac(dot(uv*size,float2(.06711056,.00583715))))-.5;
    return saturate(c+dither/255.);
}

float4 pixel(float4 pos:SV_Position):SV_Target {
    float2 uv=pos.xy/size;
    float aspect=size.x/size.y;
    float4 color;
    [branch] if(palette<2.5) color=fjord(pos);
    else color=float4(winter(uv,aspect,seconds),1.);
    [branch] if(frac(palette)>.125) {
        float4 flakes=snowfall(uv,aspect,seconds,size.y);
        color.rgb=color.rgb*(1.-flakes.a)+flakes.rgb;
    }
    return color;
}
