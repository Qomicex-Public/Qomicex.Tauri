import React from 'react'
import { createRoot } from 'react-dom/client'
import App from './App.tsx'
import './index.css'

// 后台任务示例（manifest.contributes.backgroundTasks）：只写一条日志，不改文件。
window.__PLUGIN_API__?.registerMethod('hello.backgroundTick', () => {
  console.log('[hello-plugin] background tick')
})

const rootEl = document.getElementById('root')
if (rootEl) createRoot(rootEl).render(<React.StrictMode><App /></React.StrictMode>)
