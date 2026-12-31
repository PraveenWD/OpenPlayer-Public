import {useId,type ReactNode} from 'react'

export function LoadingRing({className='',label}:{className?:string;label?:string}){
  const trail=useId()
  // A single half ring fades from its rounded leading edge. Only the outer
  // SVG rotates, so TV WebViews need not repaint a changing stroke each frame.
  return <svg className={'loading-ring '+className} viewBox="0 0 48 48" focusable="false"
    aria-hidden={label?undefined:true} role={label?'status':undefined} aria-label={label}>
    <defs>
      <linearGradient id={trail} gradientUnits="userSpaceOnUse" x1="24" y1="1.75" x2="24" y2="46.25">
        <stop stopColor="currentColor"/>
        <stop offset=".5" stopColor="currentColor" stopOpacity=".71"/>
        <stop offset=".75" stopColor="currentColor" stopOpacity=".52"/>
        <stop offset=".93" stopColor="currentColor" stopOpacity=".28"/>
        <stop offset=".98" stopColor="currentColor" stopOpacity=".12"/>
        <stop offset="1" stopColor="currentColor" stopOpacity="0"/>
      </linearGradient>
    </defs>
    <path d="M24 46.25a22.25 22.25 0 0 1 0-44.5" fill="none" stroke={'url(#'+trail+')'} strokeWidth="2.5" strokeLinecap="round"/>
  </svg>
}

export function LoadingStatus({children}:{children:ReactNode}){
  return <p className="loading-status" role="status"><LoadingRing/><span>{children}</span></p>
}
