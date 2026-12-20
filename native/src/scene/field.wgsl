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
fn dim(world:vec3f,normal:vec3f)->f32{
    if scene.quality.z<0.5{return 1.;}
    var c=scene.light_near*vec4f(world,1.);
    var layer=0;
    if max(abs(c.x),abs(c.y))>0.972 && scene.quality.z>1.5{
        c=scene.light_far*vec4f(world,1.);
        layer=1;
    }
    let st=c.xy*vec2f(0.5,-0.5)+vec2f(0.5);
    if max(abs(c.x),abs(c.y))>=1. || c.z>1. || c.z<0.{return 1.;}
    let bias=0.000061+(1.-abs(normal.y))*0.000099;
    let sample_depth=c.z-bias;
    if scene.quality.z<1.5{return textureSampleCompareLevel(shadow,shadow_filter,st,layer,sample_depth);}
    let d=0.68/vec2f(textureDimensions(shadow));
    let a=textureSampleCompareLevel(shadow,shadow_filter,st+d,layer,sample_depth);
    let b=textureSampleCompareLevel(shadow,shadow_filter,st-d,layer,sample_depth);
    let e=textureSampleCompareLevel(shadow,shadow_filter,st+vec2f(d.x,-d.y),layer,sample_depth);
    let f=textureSampleCompareLevel(shadow,shadow_filter,st+vec2f(-d.x,d.y),layer,sample_depth);
    return 0.25*(a+b+e+f);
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
    let seen=select(textureSampleLevel(fog,linear_edge,uv,0.).x,1.,studio || k>6.5);
    if k>2.5 && k<4.5{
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
        // Use three non-parallel scales so the ground has no visible tile grid.
        let axis=vec2f(0.829,0.559);
        let rotated=vec2f(dot(f.world.xz,axis),dot(f.world.xz,vec2f(-axis.y,axis.x)));
        let region=grain_at(rotated*0.00326+vec2f(0.283),0.);
        let ridge=grain_at(f.world.zx*vec2f(0.0092,0.0071)+0.0014*region.gb,max(0.,base_lod-1.6));
        let b=grain_at(rotated*0.0482+ridge.gb*0.0015,base_lod);
        let pale=smoothstep(0.24,0.82,ridge.g*0.25+region.g*0.57+region.b*0.18);
        let angle=1.-smoothstep(0.76,0.998,n.y);
        let base=mix(vec3f(0.038,0.068,0.104),vec3f(0.074,0.104,0.139),pale);
        c=mix(base,vec3f(0.057,0.063,0.075),angle);
        c*=0.86+0.12*b.r+0.11*b.g+0.14*(region.a-0.5);
        if materials>0.5{
            let grit=grain_at(f.world.xz*0.193,base_lod+0.36);
            c*=0.87+0.23*grit.b+0.065*b.g;
            n=normalize(n+vec3f(grit.r-0.5,0.,grit.a-0.5)*0.103);
            if materials>1.5{
                let vein=1.-smoothstep(0.004,0.019,abs(region.g+0.16*ridge.g-0.44));
                c*=1.-vein*0.15;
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
        let q=f.local.xz+f.local.y*vec2f(0.36,1.21);
        if materials>0.5{
            let scratch=grain_at(q*vec2f(0.087,1.82),0.);
            let wear=grain_at(q*0.164,1.);
            c*=0.988+0.18*(wear.g-0.5)+0.13*(scratch.r-0.5);
            rough=clamp(rough+0.24*(scratch.a-0.5)+0.17*(wear.g-0.5),0.16,0.93);
            if materials>1.5 && f.surface.w<0.5{
                n=normalize(n+vec3f(scratch.r-0.5,wear.r-0.5,scratch.b-0.5)*0.034);
            }
        }
    }
    let shadowing=dim(f.world,n);
    let cos_l=max(0.,dot(n,sun));
    let env=0.52+0.48*n.y;
    let extra=select(0.68,1.0,studio);
    let sky=mix(vec3f(0.077,0.092,0.131),vec3f(0.425,0.525,0.717),env);
    var radiance=c*(sky*0.85+cos_l*shadowing*vec3f(1.06,0.941,0.795));
    if !ground{
        let half_vector=normalize(view+sun);
        let half_dot=max(0.,dot(n,half_vector));
        let exponent=mix(172.,5.,rough*rough);
        let basis=mix(vec3f(0.044),c,metal);
        let specular=basis*pow(half_dot,exponent)*(1.08+exponent*0.059)*shadowing;
        let edge=pow(1.-clamp(dot(view,n),0.,1.),3.);
        let rim=pow(max(0.,dot(n,normalize(vec3f(0.64,0.64,-0.77)))),4.);
        radiance+=specular+vec3f(0.18,0.29,0.43)*(edge*0.43+rim*0.48)*extra;
        if light>0.5 || studio{
            let reflection=reflect(-view,n);
            let sheet=smoothstep(0.46,0.6,reflection.y)*(1.-smoothstep(0.71,0.88,reflection.y));
            let rimlight=pow(max(0.,dot(reflection,normalize(vec3f(0.05,0.77,-0.54)))),9.);
            radiance+=basis*(1.-rough)*(sheet*0.55+rimlight*1.63)*extra;
            radiance+=vec3f(0.16,0.084,0.036)*max(0.,dot(n,vec3f(0.94,0.26,0.14)))*extra;
        }
        radiance+=c*f.surface.b*(0.9+0.12*sin(3.*scene.eye.w));
    }
    if light>1.5{radiance+=(c+vec3f(0.08))*scatter(f.world);}
    let color=gamma_col(max(vec3f(0.),radiance)*select(0.95,1.18,studio));
    let ink=mix(vec3f(0.026,0.070,0.138),color*vec3f(0.41,0.55,0.68),0.61);
    let known=mix(ink,color*vec3f(0.57,0.64,0.72),smoothstep(0.06,0.48,seen));
    return vec4f(mix(known,color,smoothstep(0.51,0.94,seen)),1.);
}
