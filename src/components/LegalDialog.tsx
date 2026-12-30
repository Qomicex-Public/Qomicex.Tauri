// Copyright (C) 2026 Qomicex Launcher Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

// src/components/LegalDialog.tsx
import ReactMarkdown from 'react-markdown'
import rehypeRaw from 'rehype-raw'
import remarkGfm from 'remark-gfm'
import { Dialog, DialogHeader, DialogTitle, DialogBody, DialogFooter } from './ui'
import { Button } from './ui'
import { useI18n } from '../i18n/index.tsx'

interface LegalDialogProps {
  open: boolean
  onClose: () => void
}

export function LegalDialog({ open, onClose }: LegalDialogProps) {
  const { t } = useI18n()
  return (
    <Dialog open={open} onClose={onClose} className="max-w-xl">
      <DialogHeader onClose={onClose}>
        <DialogTitle>{t('dialogs.legal.title')}</DialogTitle>
      </DialogHeader>
      <DialogBody className="max-h-dialog-md overflow-y-auto">
        <article className="prose max-w-none dark:prose-invert prose-headings:mt-6 prose-headings:mb-3 prose-headings:font-bold prose-headings:text-primary prose-h1:text-2xl prose-h2:text-lg prose-h3:text-base prose-p:my-3 prose-p:leading-relaxed prose-ul:my-2 prose-ul:list-disc prose-ul:pl-5 prose-ol:my-2 prose-ol:pl-5 prose-li:my-1.5 prose-strong:text-foreground prose-code:rounded prose-code:bg-background/50 prose-code:px-1 prose-code:py-0.5 prose-code:text-foreground prose-pre:rounded-xl prose-pre:border prose-pre:border-border/60 prose-pre:bg-background/50 prose-a:text-primary hover:prose-a:text-primary/80 prose-blockquote:border-l-primary prose-blockquote:text-muted-foreground break-words">
          <ReactMarkdown remarkPlugins={[remarkGfm]} rehypePlugins={[rehypeRaw]}>
            {t('dialogs.legal.content')}
          </ReactMarkdown>
        </article>
      </DialogBody>
      <DialogFooter>
        <Button onClick={onClose}>{t('common.close')}</Button>
      </DialogFooter>
    </Dialog>
  )
}
