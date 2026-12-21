struct Scene {
    view : mat4x4f,
    light_near : mat4x4f,
    light_far : mat4x4f,
    eye : vec4f,
    quality : vec4f,
    flash : vec4f,
    volume : vec4f,
};
@group(0) @binding(0) var<uniform> scene : Scene;
@group(1) @binding(0) var shadow : texture_depth_2d_array;
@group(1) @binding(1) var shadow_filter : sampler_comparison;
@group(1) @binding(2) var terrain : texture_2d<f32>;
@group(1) @binding(3) var grain : sampler;
@group(1) @binding(4) var fog : texture_2d<f32>;
@group(1) @binding(5) var linear_edge : sampler;

struct In {
    @location(0) position:vec3f,
    @location(1) normal:vec3f,
    @location(2) albedo:vec4f,
    @location(3) surface:vec4f,
    @location(4) x:vec4f,
    @location(5) y:vec4f,
    @location(6) z:vec4f,
    @location(7) offset:vec4f,
    @location(8) tint:vec4f,
    @location(9) flags:vec4f
};
struct Out {
    @builtin(position) clip:vec4f,
    @location(0) world:vec3f,
    @location(1) local:vec3f,
    @location(2) normal:vec3f,
    @location(3) albedo:vec3f,
    @location(4) surface:vec4f,
    @location(5) flags:vec4f,
};
fn position(input:In)->vec4f{
    return mat4x4f(input.x,input.y,input.z,input.offset)*vec4f(input.position,1.);
}
@vertex fn near_shadow(input:In)->@builtin(position) vec4f{
    return scene.light_near*position(input);
}
@vertex fn far_shadow(input:In)->@builtin(position) vec4f{
    return scene.light_far*position(input);
}
@vertex fn vertex(input:In)->Out{
    let w=position(input);
    let inverse_t=mat3x3f(cross(input.y.xyz,input.z.xyz),cross(input.z.xyz,input.x.xyz),cross(input.x.xyz,input.y.xyz));
    var normal=normalize(inverse_t*input.normal);
    if dot(input.x.xyz,cross(input.y.xyz,input.z.xyz))<0. {normal=-normal;}
    let c=input.albedo.rgb*input.albedo.rgb;
    let paint=select(mix(c,input.tint.rgb,input.surface.w),c*input.tint.rgb,input.flags.x>=3.);
    return Out(scene.view*w,w.xyz,input.position,normal,paint,input.surface,input.flags);
}
fn sample_shadow(c:vec4f, layer:i32, bias:f32)->f32{
    let st=c.xy*vec2f(0.5,-0.5)+vec2f(0.5);
    if max(abs(c.x),abs(c.y))>=1. || c.z>1. || c.z<0.{return 1.;}
    let sample_depth=c.z-bias;
    if scene.quality.z<1.5{return textureSampleCompareLevel(shadow,shadow_filter,st,layer,sample_depth);}
    let d=0.68/vec2f(textureDimensions(shadow));
    let a=textureSampleCompareLevel(shadow,shadow_filter,st+d,layer,sample_depth);
    let b=textureSampleCompareLevel(shadow,shadow_filter,st-d,layer,sample_depth);
    let e=textureSampleCompareLevel(shadow,shadow_filter,st+vec2f(d.x,-d.y),layer,sample_depth);
    let f=textureSampleCompareLevel(shadow,shadow_filter,st+vec2f(-d.x,d.y),layer,sample_depth);
    return 0.25*(a+b+e+f);
}
fn dim(world:vec3f,normal:vec3f)->f32{
    if scene.quality.z<0.5{return 1.;}
    let c=scene.light_near*vec4f(world,1.);
    let edge=max(abs(c.x),abs(c.y));
    let bias=0.000072+(1.-abs(normal.y))*0.000128;
    if scene.quality.z<1.5 || edge<0.87 {
        return sample_shadow(c,0,bias);
    }
    let distant=sample_shadow(scene.light_far*vec4f(world,1.),1,bias*1.065);
    if edge>0.98 {return distant;}
    return mix(sample_shadow(c,0,bias),distant,smoothstep(0.87,0.98,edge));
}
fn grain_at(uv:vec2f,lod:f32)->vec4f{return textureSampleLevel(terrain,grain,uv,lod);}
fn gamma_col(c:vec3f)->vec3f{
    let tone=c*(2.45*c+vec3f(0.04))/(c*(2.18*c+vec3f(0.59))+vec3f(0.17));
    return pow(clamp(tone,vec3f(0.),vec3f(1.)),vec3f(0.45454));
}
fn scatter(point:vec3f)->vec3f{
    let r=scene.flash.xyz-point;
    let light=scene.flash.w/(0.44+dot(r,r)*0.45);
    return vec3f(1.,0.415,0.123)*light;
}
@fragment fn fragment(f:Out)->@location(0) vec4f{
    let k=f.flags.x;
    let ground=k>0.5 && k<1.5;
    let studio=scene.quality.w>0.5 && scene.quality.w<1.5;
    let tactical=scene.quality.w>1.5;
    let sun=normalize(vec3f(-0.52,0.84,0.34));
    var n=normalize(f.normal);
    let view=scene.eye.xyz;
    let light=scene.quality.y;
    let materials=scene.quality.x;
    let uv=f.world.xz/768.+vec2f(0.5);
    let seen=select(textureSampleLevel(fog,linear_edge,uv,0.).x,1.,studio || (k>6.5 && k<7.5));
    if k>2.5 && k<4.5{
        if k>3.01 && k<3.10 {
            let footprint=abs(f.local.xz);
            let falloff=length(footprint*footprint);
            if falloff>1. { discard; }
            let opacity=1.-smoothstep(0.41,1.,falloff);
            return vec4f(0.009,0.015,0.037,f.flags.y*opacity*smoothstep(0.24,0.84,seen));
        }
        if k>3.1 && k<3.41 {
            let across=abs(f.local.z);
            let edge=1.-smoothstep(0.73,1.,across);
            let ink=1.-smoothstep(0.24,0.48,abs(fract(f.local.x*2.7+0.17*across)-0.5));
            let band=0.53+0.47*ink*clamp(0.27/scene.volume.x,0.,1.);
            return vec4f(0.011,0.018,0.031,f.flags.y*edge*band*smoothstep(0.46,0.93,seen));
        }
        let d2=dot(f.local.xz,f.local.xz);
        if d2>=1.{discard;}
        if k<3.5{return vec4f(0.012,0.024,0.043,(1.-smoothstep(0.03,1.,d2))*f.flags.y);}
        return vec4f(f.albedo,exp(-3.8*d2)*f.flags.y);
    }
    if k>4.5 && k<5.5{return vec4f(f.albedo,f.flags.y);}
    var c=f.albedo;
    if f.flags.w>0. && abs(n.y)>0.51{
        let guide=fract((f.local.x*sign(n.y)-f.flags.z)*f.flags.w*3.04);
        let tooth=smoothstep(0.04,0.17,guide)*(1.-smoothstep(0.83,0.96,guide));
        c*=0.66+0.44*tooth;
    }
    var metal=min(f.surface.r,select(0.49,0.91,light>0.5));
    var rough=clamp(f.surface.g,0.19,0.94);
    let base_lod=max(0.,scene.volume.w);
    if ground{
        // Ground in metres. The broad bands establish a cool shale bed.
        // Fine aggregate stays local, with denser gravel at the fissures.
        let axis=vec2f(0.829,0.559);
        let rotated=vec2f(dot(f.world.xz,axis),dot(f.world.xz,vec2f(-axis.y,axis.x)));
        let region=grain_at(rotated*0.00326+vec2f(0.283),0.);
        let ridge=grain_at(f.world.zx*vec2f(0.0092,0.0071)+0.0014*region.gb,max(0.,base_lod-1.6));
        let b=grain_at(rotated*0.0482+ridge.gb*0.0015,base_lod);
        let pale=smoothstep(0.27,0.73,0.54*region.g+0.307*ridge.g+0.153*region.b);
        let face=1.-smoothstep(0.775,0.998,n.y);
        let section=ridge.g+0.151*b.g+0.084*region.g;
        let seam=abs(section-0.554);
        let shelf=smoothstep(0.436,0.53,section);
        let fracture=smoothstep(0.367,0.659,b.b);
        let crack=(1.-smoothstep(0.002,0.019,seam))*fracture;
        let base=mix(vec3f(0.034,0.056,0.088),vec3f(0.089,0.127,0.164),pale);
        c=mix(base,vec3f(0.068,0.076,0.097),face);
        c*=(0.792+0.115*b.b+0.168*b.g+0.106*shelf-0.153*crack)*f.albedo.r;
        let mica=grain_at(f.world.xz*0.173+0.0024*ridge.gb,base_lod+1.35);
        let stain=smoothstep(0.46,0.732,ridge.g*0.6+b.g*0.323+region.g*0.077);
        c=mix(c,vec3f(0.151,0.104,0.073),0.226*stain);
        let gravel=smoothstep(0.596,0.826,mica.g);
        let powder=smoothstep(0.36,0.773,b.g*0.41+mica.g*0.59);
        c*=0.813+0.248*mica.b+0.144*powder+0.081*gravel;
        if materials>0.5{
            let grit=grain_at(f.world.zx*0.0923+0.0017*ridge.gb,base_lod+0.78);
            let grit_height=smoothstep(0.613,0.851,grit.g);
            let relief=vec2f(mica.r+grit_height*0.27,mica.a-grit_height*0.224)-vec2f(0.5);
            let band=grain_at(rotated*vec2f(0.028,0.139)+0.003*region.gb,base_lod+0.43);
            let flank=1.-smoothstep(0.04,0.23,seam);
            n=normalize(n+vec3f(relief.x,0.,relief.y)*0.328);
            c*=0.774+0.308*grit.b+0.174*band.g-0.147*crack;
            if materials>1.5{
                // Read a short height gradient across the coarse aggregate.
                // Coarser mip levels replace it as the camera pulls away.
                let at=f.world.xz*vec2f(0.052,0.064)+0.0018*region.gb;
                let sand=grain_at(at,base_lod+0.19);
                let spacing=min(0.0032,max(0.00085,scene.volume.x*0.05));
                let east=grain_at(at+vec2f(spacing,0.),base_lod+0.19);
                let south=grain_at(at+vec2f(0.,spacing),base_lod+0.19);
                let layer=vec2f(sand.b)-vec2f(east.b,south.b);
                let detail=1.-smoothstep(0.025,0.125,scene.volume.x);
                let grit_scale=(0.44+0.92*flank+0.85*face)*detail;
                n=normalize(n+vec3f(layer.x,0.,layer.y)*grit_scale);
                let dark=(1.-smoothstep(0.06,0.365,sand.b))*grit_scale;
                let bright=smoothstep(0.56,0.947,sand.b)*grit_scale;
                let oxide=smoothstep(0.659,0.888,band.g*0.55+grit.g*0.45);
                c*=(1.-0.339*dark+0.327*bright)*(0.995+0.232*(grit.a-0.5)*detail);
                c+=oxide*vec3f(0.058,0.023,0.009);
                n=normalize(n+vec3f(b.g-0.5,0.,band.b-0.5)*(0.105+0.145*flank));
            }
        }
        let border=max(abs(f.world.x),abs(f.world.z));
        if border>382.8{c=mix(c,vec3f(0.046,0.24,0.32),0.66);}
        if tactical{
            let lines=abs(fract(f.world.xz/48.+0.5)-0.5);
            let line=1.-smoothstep(0.001,0.014,min(lines.x,lines.y));
            c=vec3f(0.013,0.046,0.098)+0.26*c+vec3f(0.005,0.022,0.035)*line;
        }
    }else if k>1.5 && k<2.5{
        let radial=length(f.local.xz);
        let pattern=smoothstep(0.912,0.922,radial)*(1.-smoothstep(0.923,0.935,radial));
        if radial>1.{discard;}
        c=mix(vec3f(0.046,0.087,0.136),vec3f(0.006,0.021,0.057),radial)+pattern*vec3f(0.06,0.21,0.294);
        rough=0.49;metal=0.31;
    }else{
        if k>7.05 && k<7.5 && n.y>0.792 {
            let at=(f.local.xz+vec2f(0.5))*vec2f(5.,2.);
            let along=min(fract(at),vec2f(1.)-fract(at));
            let fine=min(along.x,along.y);
            let lod=smoothstep(0.03,1.1,scene.volume.x);
            let seam=1.-smoothstep(0.004,0.012+lod*0.015,fine);
            let edge=smoothstep(0.012,0.017,fine)*(1.-smoothstep(0.017,0.026,fine));
            let pin=1.-smoothstep(0.006,0.019,length(along-vec2f(0.057)));
            let tile=fract(dot(floor(at),vec2f(0.717,0.631)));
            c*=(0.74+0.225*tile)*(1.-0.77*seam-0.56*pin+0.248*edge);
            metal=0.39;
            rough=0.637;
        }
        let q=f.local.xz+f.local.y*vec2f(0.36,1.21);
        if materials>0.5{
            let scratch=grain_at(q*vec2f(0.087,1.82),select(base_lod+1.6,0.2,studio));
            let wear=grain_at(q*0.164,select(base_lod+0.38,1.,studio));
            c*=0.988+0.18*(wear.g-0.5)+0.13*(scratch.r-0.5);
            rough=clamp(rough+0.24*(scratch.a-0.5)+0.17*(wear.g-0.5),0.16,0.93);
            if materials>1.5 && f.surface.w<0.5{
                n=normalize(n+vec3f(scratch.r-0.5,wear.r-0.5,scratch.b-0.5)*0.034);
            }
        }
    }
    let shadowing=dim(f.world,n);
    let cos_l=max(0.,dot(n,sun));
    let env=0.46+0.54*n.y;
    let sky=mix(vec3f(0.069,0.079,0.117),vec3f(0.339,0.46,0.673),max(0.,env));
    let key=vec3f(1.054,0.913,0.761)*shadowing;
    var radiance=c*(sky*0.8+cos_l*key);
    if !ground{
        // Keep the enamel and the underlying alloys distinct at a distance.
        let half_vector=normalize(view+sun);
        let half_dot=max(0.,dot(n,half_vector));
        let facing=clamp(dot(view,n),0.,1.);
        let edge=1.-facing;
        let edge3=edge*edge*edge;
        let basis=mix(vec3f(0.043),c,metal);
        let fresnel=mix(basis,vec3f(1.),edge3*edge*edge);
        let gloss=1.-rough;
        let exponent=mix(218.,5.,rough*rough);
        let specular=basis*pow(half_dot,exponent)*(0.94+exponent*0.056)*shadowing;
        let edge_light=max(0.,dot(n,normalize(vec3f(0.62,0.42,-0.83))));
        let rim=edge_light*edge_light*edge_light*edge_light;
        let chrome=clamp(0.78*metal+0.23*gloss,0.,1.);
        // Ambient light comes from above, with little bounce from the
        // underside of the machine. Preserve cool fill in cast shadows.
        let diffuse=c*(sky*(0.62+0.105*shadowing)+cos_l*key);
        radiance=diffuse*(1.-0.638*chrome)+specular*vec3f(1.22,1.043,0.902);
        radiance+=vec3f(0.139,0.249,0.437)*(edge3*0.255+rim*0.326);
        if light>0.5 || studio{
            let refl=reflect(-view,n);
            let ribbon=smoothstep(0.055,0.447,refl.y)*(1.-smoothstep(0.543,0.771,refl.y));
            let cold=max(0.,dot(refl,normalize(vec3f(-0.19,0.535,-0.805))));
            let flank=max(0.,dot(refl,normalize(vec3f(0.833,0.354,0.301))));
            let hot=mix(vec3f(0.104,0.095,0.104),vec3f(0.495,0.616,0.827),smoothstep(-0.4,0.93,refl.y));
            let studio_fill=select(0.71,1.,studio);
            let softbox=hot*0.447+vec3f(0.473,0.593,0.783)*ribbon*0.475
                       +vec3f(0.417,0.656,1.)*pow(cold,11.)*1.48
                       +vec3f(1.,0.616,0.305)*pow(flank,7.)*1.095;
            radiance+=fresnel*softbox*(0.126+0.964*gloss*gloss)*(0.514+0.486*shadowing)*studio_fill;
            if light>1.5{
                let coat=mix(0.07,0.31,f.surface.w)*gloss;
                radiance+=coat*vec3f(0.433,0.597,0.83)*(ribbon*edge3+pow(cold,66.)*0.453);
            }
        }else{
            let skybox=mix(vec3f(0.12,0.107,0.11),vec3f(0.52,0.65,0.849),clamp(n.y*0.88+0.23,0.,1.));
            radiance+=basis*gloss*0.387*skybox;
        }
        let emission=select(0.98,1.29,f.surface.b>0.65);
        radiance+=c*f.surface.b*emission*(0.93+0.072*sin(3.*scene.eye.w));
    }
    if light>1.5{radiance+=(c+vec3f(0.08))*scatter(f.world);}
    let color=gamma_col(max(vec3f(0.),radiance)*select(0.95,1.18,studio));
    let ink=mix(vec3f(0.026,0.070,0.138),color*vec3f(0.41,0.55,0.68),0.61);
    let known=mix(ink,color*vec3f(0.57,0.64,0.72),smoothstep(0.06,0.48,seen));
    return vec4f(mix(known,color,smoothstep(0.51,0.94,seen)),1.);
}
