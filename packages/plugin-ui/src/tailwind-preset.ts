// Copyright (C) 2026 Qomicex Launcher Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

import type { Config } from 'tailwindcss'

export default {
  theme: {
    extend: {
      colors: {
        border: "hsl(var(--border))",
        input: "hsl(var(--input))",
        ring: "hsl(var(--ring))",
        background: "hsl(var(--background))",
        foreground: "hsl(var(--foreground))",
        primary: {
          DEFAULT: "hsl(var(--primary))",
          foreground: "hsl(var(--primary-foreground))",
        },
        secondary: {
          DEFAULT: "hsl(var(--secondary))",
          foreground: "hsl(var(--secondary-foreground))",
        },
        destructive: {
          DEFAULT: "hsl(var(--destructive))",
          foreground: "hsl(var(--destructive-foreground))",
        },
        muted: {
          DEFAULT: "hsl(var(--muted))",
          foreground: "hsl(var(--muted-foreground))",
        },
        accent: {
          DEFAULT: "hsl(var(--accent))",
          foreground: "hsl(var(--accent-foreground))",
        },
        card: {
          DEFAULT: "hsl(var(--card))",
          foreground: "hsl(var(--card-foreground))",
        },
        popover: {
          DEFAULT: "hsl(var(--popover))",
          foreground: "hsl(var(--popover-foreground))",
        },
      },
      borderRadius: {
        xl: "calc(var(--radius) + 4px)",
        lg: "var(--radius)",
        md: "calc(var(--radius) - 2px)",
        sm: "calc(var(--radius) - 4px)",
      },
      fontSize: {
        '2xs': 'max(0.6875rem, 11px)',
        '3xs': 'max(0.625rem, 10px)',
      },
      backgroundImage: {
        'skeleton-shimmer': 'linear-gradient(to right, transparent, hsl(var(--foreground) / 0.2), transparent)',
      },
      maxHeight: {
        'dialog-sm': '55vh',
        'dialog-md': '60vh',
        'dialog-lg': '70vh',
        'dialog-xl': '76vh',
        'dialog-max': '85vh',
        'dialog-safe': 'calc(100vh - 2rem - env(safe-area-inset-top, 0px) - env(safe-area-inset-bottom, 0px))',
        'menu': 'min(320px, calc(100vh - 16px))',
        'menu-sm': 'min(38vh, 300px)',
        'panel': '34rem',
        'widget': 'calc(100vh - 7rem)',
      },
      maxWidth: {
        'toast': 'min(92vw, 560px)',
        'toast-sm': 'min(92vw, 520px)',
        'version': '45%',
        'value': '60%',
        'viewport': 'calc(100vw - 2rem)',
      },
      height: {
        'preview-sm': '60vh',
        'preview-lg': '70vh',
      },
      width: {
        'capsule': '4.25rem',
        'side-panel': 'min(30rem, 100vw)',
      },
      inset: {
        'toolbar': 'calc(50% + var(--sidebar-w, 0rem) / 2)',
      },
      aspectRatio: {
        'photo': '4 / 3',
        'skin': '4 / 7',
      },
      padding: {
        'safe-b': 'calc(0.125rem + env(safe-area-inset-bottom, 0px))',
      },
      zIndex: {
        'overlay': '200',
        'map': '500',
        'toast': '110',
        'tooltip': '9999',
        'top': '10000',
      },
      keyframes: {
        shimmer: {
          from: { transform: 'translateX(-100%)' },
          to: { transform: 'translateX(100%)' },
        },
        'sidebar-indicator': {
          '0%': { transform: 'scaleX(0)' },
          '100%': { transform: 'scaleX(1)' },
        },
        'zoom-fade-in': {
          from: { opacity: '0', transform: 'scale(0.95)' },
          to: { opacity: '1', transform: 'scale(1)' },
        },
        'zoom-fade-out': {
          from: { opacity: '1', transform: 'scale(1)' },
          to: { opacity: '0', transform: 'scale(0.97)' },
        },
        'slide-in-right': {
          from: { opacity: '0', transform: 'translateX(1rem)' },
          to: { opacity: '1', transform: 'translateX(0)' },
        },
        'slide-in-up': {
          from: { opacity: '0', transform: 'translateY(0.5rem)' },
          to: { opacity: '1', transform: 'translateY(0)' },
        },
        'label-swap': {
          from: { opacity: '0', transform: 'translateY(4px)' },
          to: { opacity: '1', transform: 'translateY(0)' },
        },
        'focus-glow': {
          '0%': { boxShadow: '0 0 0 0 hsl(var(--ring) / 0.5)' },
          '70%': { boxShadow: '0 0 0 4px hsl(var(--ring) / 0.12)' },
          '100%': { boxShadow: '0 0 0 6px hsl(var(--ring) / 0)' },
        },
      },
      animation: {
        shimmer: 'shimmer calc(1600ms * var(--anim-duration-multiplier, 1)) linear infinite',
        'sidebar-indicator': 'sidebar-indicator 200ms cubic-bezier(0.16, 1, 0.3, 1)',
        'zoom-fade-in': 'zoom-fade-in calc(150ms * var(--anim-duration-multiplier, 1)) cubic-bezier(0.16, 1, 0.3, 1) both',
        'zoom-fade-out': 'zoom-fade-out calc(120ms * var(--anim-duration-multiplier, 1)) cubic-bezier(0.7, 0, 0.84, 0) forwards',
        'slide-in-right': 'slide-in-right calc(200ms * var(--anim-duration-multiplier, 1)) cubic-bezier(0.16, 1, 0.3, 1)',
        'slide-in-up': 'slide-in-up calc(200ms * var(--anim-duration-multiplier, 1)) cubic-bezier(0.16, 1, 0.3, 1)',
        'label-swap': 'label-swap calc(180ms * var(--anim-duration-multiplier, 1)) cubic-bezier(0.16, 1, 0.3, 1)',
        'focus-glow': 'focus-glow calc(450ms * var(--anim-duration-multiplier, 1)) cubic-bezier(0.16, 1, 0.3, 1)',
      },
    },
  },
} satisfies Omit<Config, 'content'>
