import { useEffect, useState, type CSSProperties } from 'react'
import { createRoot } from 'react-dom/client'
import { desktop, subscribe } from './api'
import type { OverlayState } from './types'
import './styles.css'

function Overlay() {
  const [state, setState] = useState<OverlayState>(() => desktop
    ? { phase: 'idle', message: '', preview: '' }
    : { phase: 'recording', message: '聆听中…', preview: '实时转写预览' })
  const [level, setLevel] = useState(desktop ? 0 : 0.35)
  useEffect(() => subscribe('overlay-state', setState), [])
  useEffect(() => subscribe('overlay-rms', setLevel), [])
  if (state.phase === 'idle') return null
  const waveform = [0.42, 0.7, 1, 0.6, 0.36]
  return <div className={'capsule ' + state.phase} role="status">
    {state.phase === 'recording' ? <span className="wave" aria-hidden="true">{waveform.map((height, i) => (
      <i key={i} style={{ '--bar': (4 + height * Math.min(1, level * 2.4) * 19) + 'px' } as CSSProperties} />
    ))}</span> : <span className="phase-dot" aria-hidden="true" />}
    <span className="phase-message" title={state.message}>{state.message}</span>
    {state.preview && <span className="preview">{state.preview}</span>}
  </div>
}

createRoot(document.getElementById('root')!).render(<Overlay />)
