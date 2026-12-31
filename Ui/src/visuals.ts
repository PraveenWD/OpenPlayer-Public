// A finite 480px surface with no microphone, FFT, video readback or WebGL
// requirement. Each animation uses the same clock as the listening view.
type Brush = CanvasRenderingContext2D
const tau = Math.PI*2
const {sin,cos} = Math
const count=96
const circle=Array.from({length:count+1},(_,i)=>{
  const a=i*tau/count
  return {c:cos(a),s:sin(a),c2:cos(a*2),s2:sin(a*2),s3:sin(a*3),c3:cos(a*3)}
})
function light(c:Brush,x:number,y:number,r:number,colour:string,intensity:number){
  const halo=c.createRadialGradient(x,y,0,x,y,r)
  halo.addColorStop(0,colour)
  halo.addColorStop(1,'rgba(0,0,0,0)')
  c.globalAlpha=intensity
  c.fillStyle=halo
  c.fillRect(x-r,y-r,2*r,2*r)
}

// Project translucent folded shells about three independent axes. The
// bright rim and interior caustic follow the same displaced surface.
export function bloom(c:Brush,t:number){
  c.save()
  c.translate(240,240)
  c.globalCompositeOperation='lighter'
  light(c,-45,-30,190,'#3d43ff',.35)
  light(c,58,46,175,'#ff297e',.28)
  const palette=['#64faff','#5256ff','#ca4fff','#ff4490','#ff9849','#56aaff']
  for(let p=0;p<6;p++){
    const a=p*tau/6,spin=a+t*.24
    const tilt=.56+.48*sin(t*.82+a),ct=cos(tilt),st=sin(tilt)
    const sx=cos(spin),sy=sin(spin),angle=t*1.27+a*1.4
    const c1=cos(angle),s1=sin(angle),c2=cos(t*.77-a),s2=sin(t*.77-a)
    const ink=c.createLinearGradient(-169*sx,-169*sy,156*sx,156*sy)
    ink.addColorStop(0,palette[(p+2)%6])
    ink.addColorStop(.49,palette[(p+1)%6])
    ink.addColorStop(.86,palette[p])
    ink.addColorStop(1,'#fff3da')
    c.fillStyle=ink
    c.strokeStyle=ink
    let tipX=0,tipY=0,front=-1e6
    for(let j=0;j<9;j++){
      const f=j/8
      c.beginPath()
      for(let i=0;i<count;i++){
        const q=circle[i]
        const r=140+17*(q.s3*c1+q.c3*s1)+15*(q.c2*c2-q.s2*s2)-34*f*f
        const u=r*q.c+16, v=r*q.s
        const z=46*(q.s2*c1+q.c2*s1)+19*sin(a+t)-f*26
        const y=v*ct-z*st, depth=v*st+z*ct
        const k=655/(655-depth)
        const px=k*(sx*u-sy*y),py=k*(sy*u+sx*y)
        if(i===0)c.moveTo(px,py)
        else c.lineTo(px,py)
        if(j===0&&depth>front){front=depth;tipX=px;tipY=py}
      }
      c.closePath()
      c.globalAlpha=j===0?.069:.012
      c.fill()
      c.lineWidth=j===0?1.55:1.4+6*f
      c.globalAlpha=j===0?.8:.185*(1-f)+.015
      c.stroke()
    }
    light(c,tipX,tipY,32,palette[p],.35)
    light(c,tipX,tipY,7,'#fff7ec',.5)
  }
  c.restore()
}

// A pair of twisting, backlit ribbons. Thickness and colour evolve with
// depth, without allocating an image or texture for each frame.
export function silk(c:Brush,t:number){
  c.save()
  c.translate(240,240)
  c.globalCompositeOperation='lighter'
  light(c,-60,-10,164,'#154dff',.27)
  light(c,80,18,150,'#ff426e',.25)
  for(let band=0;band<3;band++){
    const bias=band*tau/3+t*.84
    const ink=c.createLinearGradient(-218,-30,218,30)
    const colours=[
      ['#1846ff','#24eaff','#b4eaff','#8963ff'],
      ['#843bff','#ce45ff','#ff5181','#ff9947'],
      ['#197aff','#1652ff','#a23cff','#f332bc']
    ][band]
    ink.addColorStop(0,'rgba(0,0,0,0)')
    colours.forEach((col,i)=>ink.addColorStop(.08+i*.28,col))
    ink.addColorStop(1,'rgba(0,0,0,0)')
    c.strokeStyle=ink
    for(let j=0;j<29;j++){
      const v=j/14-1
      c.beginPath()
      for(let i=0;i<=96;i++){
        const u=i/48-1,falloff=1-u*u
        const twist=3.8*u+bias
        const y=falloff*(66*sin(4.1*u+bias)+22*sin(7*u-t)+v*51*cos(twist))
        const z=falloff*(58*cos(3*u+bias)+v*48*sin(twist)),k=630/(630-z)
        if(i)c.lineTo(216*u*k,y*k)
        else c.moveTo(-216,0)
      }
      c.globalAlpha=j%28===0?.73:.096+.056*v
      c.lineWidth=j%28===0?1.6:2.35
      c.stroke()
    }
  }
  c.restore()
}
