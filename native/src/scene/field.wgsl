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
@group(1) @binding(6) var silt : texture_2d<f32>;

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
// Sample a fixed patch at each vertex of a triangular grid. Neighbouring
// cells share two patches on their edge, so neither UVs nor lighting jump.
fn soil_offset(tile:vec2f)->vec2f{
    let t=fract(vec3f(tile.xyx)*vec3f(0.1031,0.1030,0.0973));
    let p=t+vec3f(dot(t,t.yzx+vec3f(33.33)));
    return fract((p.xx+p.yz)*p.zy);
}
fn soil_at(xz:vec2f, cell_size:f32, scale:f32, lod:f32)->vec4f{
    let row=xz.y*1.1547005;
    let grid=vec2f(xz.x-0.5*row,row)*cell_size;
    let tile=floor(grid);
    let xy=fract(grid);
    let flip=xy.x+xy.y>1.;
    let st=select(xy,1.-xy.yx,flip);
    let bary=vec3f(max(0.,1.-st.x-st.y),st);
    let power=bary*bary*bary;
    let weights=power/dot(power,vec3f(1.));
    let a=soil_offset(tile+select(vec2f(0.),vec2f(1.),flip));
    let b=soil_offset(tile+vec2f(1.,0.));
    let c=soil_offset(tile+vec2f(0.,1.));
    let uv=xz*scale;
    return weights.x*textureSampleLevel(silt,grain,uv+a,lod)
          +weights.y*textureSampleLevel(silt,grain,uv+b,lod)
          +weights.z*textureSampleLevel(silt,grain,uv+c,lod);
}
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
        if k>4.31 {
            let ring=1.-smoothstep(0.019,0.12,abs(d2-0.8));
            return vec4f(f.albedo,f.flags.y*ring);
        }
        if k>4.11 {
            // Advect grain with the plume, never with the moving camera.
            let p=f.local.xz*0.119+vec2f(f.flags.w*0.571,f.flags.z*0.063);
            let density=textureSampleLevel(silt,grain,p,1.).r;
            let density2=textureSampleLevel(silt,grain,p*1.94-vec2f(0.,f.flags.z*0.16),0.).g;
            let w=density*0.52+density2*0.48;
            let edge=1.-smoothstep(0.03,0.98,d2+(w-0.5)*0.46);
            let opacity=edge*(0.47+0.53*w)*(1.-smoothstep(0.78,1.,d2));
            return vec4f(f.albedo*(0.74+w*0.52),f.flags.y*opacity);
        }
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
        // The large scan covers 25 m. At close range the fourth channel
        // supplies a second bed of small angular stones. Both stay fixed
        // to the plateau as the camera moves, including across mip levels.
        let p=f.world.xz;
        let lod=scene.volume.y;
        let region=textureSampleLevel(silt,grain,p*0.00431+vec2f(0.76,0.48),max(4.5,lod-0.9));
        var earth:vec4f;
        if materials<0.5 {
            // Use one patch on low-end GPUs. The broad region already
            // sampled for mineral colour breaks up obvious repetitions.
            let uv_low=p*0.04+(region.gb-vec2f(0.47,0.537))*0.31;
            earth=textureSampleLevel(silt,grain,uv_low,max(1.,lod));
        }else{
            earth=soil_at(p,0.0691,0.04,max(0.,lod));
        }
        // Use the terrain normal before fine pebbles perturb it.
        let grade=length(n.xz)/max(n.y,0.12);
        let relief=dot(n.xz,normalize(vec2f(-0.76,0.53)));
        let slope=smoothstep(0.045,0.39,grade);
        let mineral=smoothstep(0.260,0.687,region.r-0.047*earth.r+0.12*slope);
        let wear=smoothstep(0.206,0.82,earth.r);
        let deposit=mix(vec3f(0.044,0.071,0.113),vec3f(0.085,0.107,0.144),mineral);
        let exposed=mix(vec3f(0.036,0.053,0.081),vec3f(0.091,0.092,0.108),wear);
        c=mix(deposit,exposed,0.097+0.756*slope);
        c*=(0.676+0.563*earth.r+0.084*wear)*f.albedo.r;
        if materials>0.5 && !tactical{
            let tilt=earth.gb-vec2f(0.47059,0.53725);
            n=normalize(n+vec3f(tilt.x,0.,tilt.y)*(1.08+0.746*slope));
            let close=1.-smoothstep(0.018,0.081,scene.volume.x);
            let amount=select(0.73,0.96,materials>1.5)+0.195*mineral+0.08*slope;
            if close>0.{
                let fine_lod=max(select(1.,0.,materials>1.5),lod+3.04);
                let grit=soil_at(p,0.338,0.341,fine_lod).a;
                let rust=smoothstep(0.514,0.851,grit)*(0.24+mineral);
                c*=1.+close*amount*(grit-0.51);
                c+=vec3f(0.049,0.019,0.003)*(close*rust);
            }
        }
        let shoulder=smoothstep(0.042,0.245,grade);
        let face=relief;
        c*=clamp(1.+face*1.35,0.60,1.42);
        c+=vec3f(0.041,0.024,0.004)*shoulder;
        // A restrained contour at two-metre intervals on inclined ground.
        let band=abs(fract(f.world.y*0.5+0.5)-0.5);
        let feather=clamp(grade*scene.volume.x*0.64,0.008,0.14);
        let rim_line=(1.-smoothstep(0.006,0.006+feather,band))*shoulder;
        c*=1.-0.27*rim_line*(1.-smoothstep(0.24,0.76,scene.volume.x));
        let border=max(abs(f.world.x),abs(f.world.z));
        if border>382.8{c=mix(c,vec3f(0.046,0.24,0.32),0.66);}
        if tactical{
            let lines=abs(fract(f.world.xz/48.+0.5)-0.5);
            let line=1.-smoothstep(0.001,0.014,min(lines.x,lines.y));
            c=vec3f(0.013,0.046,0.098)+0.26*c+vec3f(0.005,0.022,0.035)*line;
        }
    }else if k>1.5 && k<2.5{
        // Brushed steel on the editor bench. A machined edge and two
        // narrow joints remain legible as the preview changes scale.
        let q=abs(f.local.xz);
        let edge=max(q.x,q.y);
        if q.x+q.y>1.952{discard;}
        let seam=1.-smoothstep(0.003,0.011,abs(q.x-0.675));
        let trim=smoothstep(0.966,0.985,edge);
        let grain_level=grain_at(f.local.xz*vec2f(0.16,1.72),1.).r;
        let mount=length((q-vec2f(0.909,0.85))*vec2f(1.,0.54));
        let fastener=1.-smoothstep(0.009,0.018,mount);
        let collar=1.-smoothstep(0.017,0.028,mount);
        c=vec3f(0.062,0.066,0.065)*(0.80+0.34*grain_level-0.56*seam+0.92*trim-0.58*collar+1.24*fastener);
        rough=0.74-0.23*trim-0.30*fastener;metal=0.42;
    }else{
        // Sealed pre-war lift. Project the same scanned aggregate on
        // horizontal and vertical faces in metres. The ageing stays fixed
        // when the camera moves. Reserve 9 for concrete, 10 for steel.
        if k>8.5 && k<10.5 {
            let steel=k>9.5;
            let top=abs(n.y)>0.7;
            let wall=select(f.world.xy,f.world.zy,abs(n.x)>0.7);
            let xy=select(wall,f.world.xz,top);
            let a=abs(f.local);
            let rim=max(min(a.x,a.y),min(max(a.x,a.y),a.z));
            let edge=smoothstep(0.469,0.499,rim);
            let toe=select(smoothstep(-1.4,1.3,f.local.y),1.,top);
            metal=select(0.03,0.54,steel);
            rough=select(0.86,0.54,steel);
            c*=select(0.81+0.29*toe,0.96,top)*(1.+edge*select(-0.19,0.26,steel));
            if materials>0.5 {
                let px=max(scene.volume.x,0.001);
                let lod=log2(px*1024.);
                let dirt=textureSampleLevel(silt,grain,xy*vec2f(0.096,0.075),lod-3.49);
                let fines=textureSampleLevel(silt,grain,xy*0.473,lod-1.08);
                let run=textureSampleLevel(silt,grain,xy*vec2f(0.198,0.025),lod-2.6);
                let st=select(0.67*run.a+0.33*dirt.a,dirt.a,top);
                let grit=fines.a-0.486;
                let weather=(dirt.r-0.5)*1.21+grit*0.72+(st-0.48)*0.63;
                c*=1.+weather*select(0.86,0.56,steel);
                let patina=smoothstep(0.66,0.86,st+0.15*edge+grit*0.44);
                c=mix(c,select(vec3f(0.14,0.118,0.099),vec3f(0.222,0.086,0.033),steel),0.66*patina);
                let bump=(fines.gb-vec2f(0.465,0.53))*select(0.72,0.27,steel);
                n=normalize(n+select(vec3f(bump,bump.y),vec3f(bump.x,0.,bump.y),top));
                rough=clamp(rough+weather*0.28-0.18*edge,0.245,0.946);
            }
        }
        if k>7.05 && k<7.5 && n.y>0.792 {
            // Five pairs of precast slabs per lane. All edge distances and
            // paint widths below are in metres, with a pixel-wide falloff.
            let lane=f.local.xz*vec2f(15.78,6.21);
            let metre=abs(lane);
            let square=(f.local.xz+vec2f(0.5))*vec2f(5.,2.);
            let tile=fract(dot(floor(square),vec2f(0.717,0.631)));
            let panel=fract(square)-vec2f(0.5);
            let to_joint=(0.5-abs(panel))*vec2f(3.156,3.105);
            let px=clamp(scene.volume.x,0.004,0.12);
            let grain_lod=max(0.,scene.volume.y+1.414);
            let wash=textureSampleLevel(silt,grain,f.world.xz*0.1047,grain_lod);
            let cracks=0.005*(wash.r-0.5);
            let dist=min(to_joint.x,to_joint.y)+cracks;
            let inset=1.-smoothstep(0.019-px,0.024+px,dist);
            let lip=(1.-smoothstep(0.046,0.058+px,dist))*(1.-inset);
            let head=length(to_joint-vec2f(0.166));
            let pin=1.-smoothstep(0.049-px,0.054+px,head);
            let screw=1.-smoothstep(0.022-px,0.028+px,head);
            let stain=1.-smoothstep(0.064,0.21,head);
            c*=vec3f(1.33,1.091,0.881)*(0.813+0.236*tile);
            c*=(0.709+0.609*wash.r)*(1.-0.727*inset+0.38*lip-0.191*stain);
            c=mix(c,vec3f(0.015,0.021,0.032),pin)+vec3f(0.154,0.136,0.101)*screw;
            // Recessed drain grating at the rear, paint at the apron.
            let end=1.-smoothstep(2.518-px,2.567+px,metre.y);
            let slot=1.-smoothstep(0.196-px,0.213+px,abs(metre.x-7.276));
            let trim=slot*end;
            let rear=lane.x<0.;
            let rib=abs(fract(lane.y*6.86)-0.5);
            let ribs=1.-smoothstep(0.156-2.18*px,0.226+2.18*px,rib);
            let grate=mix(ribs,0.382,smoothstep(0.032,0.079,px));
            let stripe=abs(fract((lane.y+lane.x)*1.376)-0.5);
            let mark=smoothstep(0.219-px,0.249+px,stripe);
            let track_end=1.-smoothstep(6.74-px,6.98+px,abs(lane.x+0.2));
            let trench=abs(metre.y-2.309);
            let contact=(1.-smoothstep(0.041,0.449,trench))*track_end;
            let soot=(0.269+0.342*wash.r)*contact*contact;
            let ledge=(1.-smoothstep(0.081,0.116+px,trench))*track_end;
            c*=1.-soot-0.18*ledge;
            c+=vec3f(0.024,0.014,0.008)*contact;
            let paint=mix(vec3f(0.031,0.044,0.053),vec3f(0.751,0.359,0.084),mark);
            let grille=mix(vec3f(0.018,0.028,0.046),vec3f(0.158,0.202,0.26),grate);
            c=mix(c,select(paint,grille,rear),trim*(0.684+0.302*wash.r));
            metal=0.186+0.389*trim;
            rough=0.707+0.102*wash.r-0.206*trim;
            if materials>0.5 {
                let speck=textureSampleLevel(silt,grain,f.world.xz*0.3841,grain_lod+1.92).a;
                let signal=1.-smoothstep(0.028,0.104,px);
                c*=1.+signal*0.674*(speck-0.493);
                let exposed=smoothstep(0.634,0.882,speck)*(0.26+lip);
                c+=vec3f(0.092,0.066,0.046)*exposed*signal;
                let nick=smoothstep(0.695,0.905,speck+wash.r*0.23);
                c=mix(c,f.albedo*0.65,select(mark,grate,rear)*trim*signal*nick*0.56);
                let tangent=wash.gb-vec2f(0.47,0.537);
                n=normalize(n+vec3f(tangent.x,0.,tangent.y)*0.328);
            }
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
    let shaded=mix(known,color,smoothstep(0.51,0.94,seen));
    if tactical && ground{
        // Re-tint the finished terrain only. Team markings retain their colours.
        let tone=dot(shaded,vec3f(0.2126,0.7152,0.0722));
        return vec4f(tone*vec3f(0.88,1.02,1.07),1.);
    }
    return vec4f(shaded,1.);
}
