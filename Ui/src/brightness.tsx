import {type CSSProperties} from 'react'
import {Icon} from './icons'
import './brightness.css'

export function Brightness({level,update}:{level:number;update:(level:number)=>void}){
  return <div className="picture-light">
    <div className="exposure">
      <Icon name="sun" size={22}/>
      <input type="range" min="0" max="200" step="1" value={level} aria-label="Brightness boost" data-primary
        aria-valuetext={level===100?'Original':level+'%'}
        style={{'--amount':level/2+'%'} as CSSProperties}
        onChange={e=>update(Number(e.currentTarget.value))}/>
      <output>{level}%</output>
    </div>
    <button className="exposure-reset" aria-label="Reset brightness to 100%" onClick={()=>update(100)}>Reset</button>
  </div>
}
