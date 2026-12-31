// Offline composition aid. The only output is a rectangle within a still.
// No identity, facial descriptor, model download or video scanning is involved.
// Binary format and detector credit: licenses/pico-MIT.txt and NOTICE.md.
declare const CASCADE:string
const bytes=Int8Array.from(atob(CASCADE),c=>c.charCodeAt(0))
const table=new DataView(bytes.buffer)
const depth=table.getUint32(8,true)
const trees=table.getUint32(12,true)
const leaves=1<<depth
const stride=8*leaves
const offsets=16
if(depth!==6||trees!==468||bytes.length!==offsets+stride*trees)throw new Error('Invalid artwork data')
const values=new Float32Array(leaves*trees)
const thresholds=new Float32Array(trees)
for(let t=0;t<trees;t++) {
  const start=offsets+t*stride+(leaves-1)*4
  for(let l=0;l<leaves;l++)values[t*leaves+l]=table.getFloat32(start+l*4,true)
  thresholds[t]=table.getFloat32(start+leaves*4,true)
}

export type Focus={x:number;y:number;size:number;score:number}
type Region={x:number;y:number;size:number;weight:number;votes:number}

function score(gray:Uint8Array,width:number,x:number,y:number,size:number) {
  let confidence=0
  for(let t=0;t<trees;t++) {
    const root=offsets-4+t*stride
    let branch=1
    for(let d=0;d<depth;d++){
      const test=root+branch*4
      const a=(y+((bytes[test]*size)>>8))*width+x+((bytes[test+1]*size)>>8)
      const b=(y+((bytes[test+2]*size)>>8))*width+x+((bytes[test+3]*size)>>8)
      branch=branch*2+(gray[a]<=gray[b]?1:0)
    }
    confidence+=values[t*leaves+branch-leaves]
    if(confidence<=thresholds[t])return 0
  }
  return confidence-thresholds[trees-1]
}

// Bound memory and work independently of the source dimensions. Yield between
// short slices so an older TV can keep accepting remote-control events.
async function compose(image:HTMLImageElement,stopped:()=>boolean):Promise<Focus|null> {
  if(stopped()||!image.naturalWidth||!image.naturalHeight)return null
  const ratio=Math.min(248/image.naturalWidth,160/image.naturalHeight,1)
  const w=Math.floor(image.naturalWidth*ratio),h=Math.floor(image.naturalHeight*ratio)
  if(w<32||h<32)return null
  const canvas=document.createElement('canvas')
  canvas.width=w;canvas.height=h
  const ctx=canvas.getContext('2d',{willReadFrequently:true})
  if(!ctx)return null
  ctx.drawImage(image,0,0,w,h)
  const src=ctx.getImageData(0,0,w,h).data
  canvas.width=canvas.height=0
  const gray=new Uint8Array(w*h)
  for(let i=0;i<gray.length;i++)gray[i]=(src[4*i]*77+src[4*i+1]*150+src[4*i+2]*29)>>8
  const regions:Region[]=[]
  let started=performance.now()
  for(let size=Math.min(w,h);size>=Math.max(22,h*.18);size=Math.floor(size*.865)){
    const margin=Math.ceil(size/2),step=Math.max(2,Math.floor(size*.082))
    for(let y=margin;y<=h-margin;y+=step) {
      for(let x=margin;x<=w-margin;x+=step) {
        const weight=score(gray,w,x,y,size)
        if(weight<=0)continue
        const nearby=regions.find(r=>Math.abs(x-r.x)<size*.31 && Math.abs(y-r.y)<size*.31 && r.size<size*1.7)
        if(nearby){
          const a=weight/(weight+nearby.weight)
          nearby.x+=(x-nearby.x)*a
          nearby.y+=(y-nearby.y)*a
          nearby.size+=(size-nearby.size)*a
          nearby.weight+=weight
          nearby.votes++
        }else if(regions.length<48)regions.push({x,y,size,weight,votes:1})
      }
      if(performance.now()-started>4){
        await new Promise(resolve=>setTimeout(resolve,0))
        if(stopped())return null
        started=performance.now()
      }
    }
  }
  let result:Focus|null=null
  for(const r of regions) {
    if(r.votes<3||r.weight<28)continue
    const size=r.size/h,x=r.x/w,y=r.y/h
    const score=Math.sqrt(r.weight)*size*(1-.34*Math.abs(.5-x))
    if(!result||score>result.score)result={x,y,size,score}
  }
  return result
}

declare global {
  interface Window {composeSeriesArt?:typeof compose}
}
window.composeSeriesArt=compose
