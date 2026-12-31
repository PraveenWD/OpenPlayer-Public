import {useLayoutEffect,useState} from 'react'
import {Icon} from './icons'
import {motionScale} from './motion'
import {preference,send,useHost,type Setting} from './native'

const accents=[
  ['Red','#E50914'],['Coral','#FF554E'],['Orange','#F18A30'],['Gold','#FFCC41'],
  ['Mint','#42D9AB'],['Green','#46D369'],['Cyan','#00BDD6'],['Sky','#51A7FF'],
  ['Blue','#386DF3'],['Violet','#996BFF'],['Rose','#E93D91'],['Silver','#D7D8DE']
]
const valid=(v:string)=>/^#[0-9a-f]{6}$/i.test(v)
const hex=(rgb:number)=>'#'+rgb.toString(16).padStart(6,'0').toUpperCase()
const channels=(v:string)=>[1,3,5].map(n=>parseInt(v.slice(n,n+2),16))
const darken=(v:string)=>'#'+channels(v).map(n=>Math.round(n*.76).toString(16).padStart(2,'0')).join('')
const luminance=(v:string)=>channels(v).reduce((sum,byte,i)=>{
  const c=byte/255
  return sum+[.2126,.7152,.0722][i]*(c<=.04045?c/12.92:((c+.055)/1.055)**2.4)
},0)
function ink(v:string){return luminance(v)>.179?'#000':'#fff'}

export function useAppearance(){
  const groups=useHost('settings')
  const system=useHost('systemDark')
  const motionOff=useHost('systemMotionOff')
  useLayoutEffect(()=>{
    const media=matchMedia('(prefers-color-scheme: dark)')
    const reduced=matchMedia('(prefers-reduced-motion: reduce)')
    const root=document.documentElement
    function apply(){
      const name=preference('theme')||'OLED Black'
      const theme=name==='System'?((system??media.matches)?'Dark':'Light'):name
      const value=preference('accent')
      const colour=theme==='Monochrome'?'#FFFFFF':valid(value)?value:accents[0][1]
      root.dataset.theme=theme.toLowerCase().split(' ')[0]
      root.dataset.accent=valid(value)&&theme!=='Monochrome'?'custom':'default'
      root.dataset.size=preference('interfaceSize')
      root.dataset.corners=preference('corners')==='Square'?'Square':'Rounded'
      root.dataset.motion=motionOff||reduced.matches?'Off':preference('motion')
      root.dataset.motionSpeed=preference('motionSpeed')||'Normal'
      root.dataset.smooth=preference('smoothMotion')==='Off'?'off':'on'
      root.style.setProperty('--motion-scale',String(motionScale()))
      root.style.setProperty('--red',colour)
      root.style.setProperty('--red-hover',colour===accents[0][1]?'#B20710':darken(colour))
      root.style.setProperty('--on-accent',ink(colour))
      root.style.setProperty('--switch-thumb',luminance(colour)>.55?'#1c1c1e':'#fff')
      // Preserve the user's exact accent on fills. Keep text and focus rings
      // readable even for pure white on light surfaces or black on dark ones.
      root.style.setProperty('--accent-text',theme==='Light'?
        (luminance(colour)>.18?'#15151a':colour):(luminance(colour)<.16?'#fff':colour))
    }
    apply()
    media.addListener(apply)
    reduced.addListener(apply)
    return ()=>{media.removeListener(apply);reduced.removeListener(apply)}
  },[groups,system,motionOff])
}

export function AppearanceOptions({setting,close}:{setting:Setting;close:()=>void}){
  const current=setting.values[setting.index]
  const initial=valid(current)?current:accents[0][1]
  const [value,edit]=useState(initial.slice(1))
  const colour=valid('#'+value)?'#'+value.toUpperCase():initial
  const save=(index:number)=>{send('setting',{key:setting.key,index});close()}
  if(setting.key==='theme')return <div className="theme-list">
    {setting.values.map((name,i)=><button key={name} className="theme-sample"
      aria-pressed={i===setting.index} onClick={()=>save(i)}>
      <i aria-hidden="true" data-look={name}><i/><i/><i/></i>{name}
      {i===setting.index&&<Icon name="check" size={22}/>}
    </button>)}
    {setting.hint&&<p>{setting.hint}</p>}
  </div>
  return <div className="colour-editor">
    <div className="colour-grid">{accents.map(([name,c])=>
      <button aria-pressed={colour===c} aria-label={name} title={name} key={name}
        onClick={()=>edit(c.slice(1))} style={{background:c,color:ink(c)}}>
        {colour===c&&<Icon name="check" size={21}/>}
      </button>)}</div>
    <label className="custom-colour"><i style={{background:colour}}/>#
      <input type="text" aria-label="Hex colour" spellCheck={false} value={value} maxLength={7}
        autoCapitalize="characters" autoComplete="off" aria-invalid={!valid('#'+value)}
        onChange={e=>edit(e.target.value.replace(/^#/,'').slice(0,6).toUpperCase())}/>
    </label>
    {['Red','Green','Blue'].map((name,i)=>{
      const rgb=channels(colour)
      return <label className="rgb-channel" key={name}>{name}
        <input type="range" aria-label={name+' channel'} value={rgb[i]} min={0} max={255} step={1}
          onChange={e=>{rgb[i]=e.target.valueAsNumber;edit(hex(rgb[0]*65536+rgb[1]*256+rgb[2]).slice(1))}}/>
        <span>{rgb[i]}</span>
      </label>
    })}
    <div className="colour-buttons">
      <button onClick={()=>save(0)}>Reset</button>
      <button disabled={!valid('#'+value)} style={{background:colour,color:ink(colour)}}
        onClick={()=>save(colour===accents[0][1]?0:parseInt(value,16)+1)}>Apply</button>
    </div>
    {preference('theme')==='Monochrome'&&<p>Your saved colour returns when you leave Monochrome.</p>}
  </div>
}
