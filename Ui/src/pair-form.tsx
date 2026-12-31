import {useLayoutEffect,useRef,useState} from 'react'
import {send,useHost} from './native'
import './pair-form.css'

// Keep codes as text. A leading zero is significant, including when pasted
// from a sender that displays its code in two groups of four.
export function PairForm({room,party=false,disabled,connect}:{
  room:string;party?:boolean;disabled:boolean;connect:(code:string)=>void
}){
  const device=useHost('device')
  const tv=device?.tv
  const nativeDigits=tv&&device?.platform==='android'
  const field=useRef<HTMLInputElement>(null)
  const [code,write]=useState('')
  const id=party?'session-pin':'server-code'
  const ready=!disabled&&code.length===8
  const digit=(key:string)=>write(value=>(value+key).slice(0,8))
  const erase=()=>write(value=>value.slice(0,-1))
  useLayoutEffect(()=>{
    write('')
    if(!tv)return
    const timer=requestAnimationFrame(()=>{
      const input=field.current
      if(!input||input.closest('[inert]'))return
      // Focus alone only reveals the input. Keep the two keypad rows and
      // Connect on screen together when a single room is found on TV.
      input.focus({preventScroll:true})
      input.form?.scrollIntoView({block:'nearest',inline:'nearest'})
    })
    // TV remotes deliver numbers to the currently focused button. Support
    // those keys even after moving off the field to the on-screen pad.
    const key=(e:KeyboardEvent)=>{
      const input=field.current
      if(!input||input.closest('[inert]')||e.isComposing||
          e.defaultPrevented||e.ctrlKey||e.metaKey||e.altKey)return
      if(e.target!==input&&(e.target instanceof HTMLInputElement||e.target instanceof HTMLTextAreaElement))return
      // A remote can deliver the next digit before Android has attached
      // its text editor. Never mix native text commits with keypad updates.
      const number=/^[0-9]$/.test(e.key)?e.key:/^(?:Digit|Numpad)([0-9])$/.exec(e.code)?.[1]
      if(number)digit(number)
      else if(e.target!==input&&(e.key==='Backspace'||e.key==='Delete'))erase()
      else return
      e.preventDefault()
      if(document.activeElement!==input)input.focus({preventScroll:true})
    }
    window.addEventListener('keydown',key)
    if(nativeDigits)send('pairInput',{active:true})
    return ()=>{
      if(nativeDigits)send('pairInput',{active:false})
      cancelAnimationFrame(timer)
      window.removeEventListener('keydown',key)
    }
  },[room,tv,nativeDigits])
  return <form className="pair-form" autoComplete="off" onSubmit={event=>{
    event.preventDefault()
    if(!ready)return
    connect(code)
    write('')
  }}>
    <label htmlFor={id}>{party?'Enter the 8-digit code shown on the host':'Enter the code shown on the other device'}</label>
    <input id={id} className="query" ref={field} inputMode={tv?'none':'numeric'} autoComplete="off" spellCheck={false}
      aria-label={party?'Pairing code':'Server code'} value={code} placeholder="0000 0000" maxLength={16}
      onChange={e=>write(e.currentTarget.value.replace(/[^0-9]/g,'').slice(0,8))}
      onKeyDown={event=>{
        if(tv&&event.key==='Enter'&&!ready){
          event.preventDefault()
          event.currentTarget.form?.querySelector<HTMLButtonElement>('.code-pad button')?.focus()
        }
      }}/>
    <button type="submit" className="cta light" disabled={!ready}>{party?'Join':'Connect'}</button>
    {tv&&<div className="code-pad" role="group" aria-label="Number pad">
      {'1234567890'.split('').map(n=><button key={n} type="button" onClick={()=>digit(n)}>{n}</button>)}
      <button type="button" onClick={()=>write('')}>Clear</button>
      <button type="button" onClick={erase} aria-label="Delete last digit">⌫</button>
    </div>}
  </form>
}
