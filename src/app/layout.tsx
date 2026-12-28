import type { Metadata, Viewport } from 'next';
import { Inter } from 'next/font/google';
import { ToastProvider } from '@/components/Toast/Toast';
import AppShell from '@/components/AppShell/AppShell';
import '@/app/globals.css';

const inter = Inter({
  subsets: ['latin'],
  variable: '--font-inter',
  display: 'swap',
});

export const metadata: Metadata = {
  metadataBase: new URL(process.env.NEXT_PUBLIC_APP_URL || 'http://localhost:3000'),
  title:       'BibleDesk — Calm, Offline-First Scripture Study',
  description: 'Calm single-pane Scripture reading and source-backed study. Windows x64 portable beta with ASV & WEB bundled offline, plus responsive web reader.',
  keywords:    ['Bible study', 'Bible reader', 'offline Bible', 'ASV', 'WEB', 'scripture', 'reading plans'],
  authors:     [{ name: 'BibleDesk' }],
  manifest:    '/manifest.json',
  appleWebApp: {
    capable: true,
    title: 'BibleDesk',
    statusBarStyle: 'black-translucent',
  },
  openGraph: {
    title:       'BibleDesk — Calm, Offline-First Scripture Study',
    description: 'Read and study public-domain Scripture calmly offline on Windows or in the browser. Zero required accounts, zero ads.',
    type:        'website',
  },
};

export const viewport: Viewport = {
  themeColor: '#faf7ed',
  width: 'device-width',
  initialScale: 1,
  maximumScale: 5,
};

export default function RootLayout({ children }: { children: React.ReactNode }) {
  return (
    <html lang="en" className={inter.variable}>
      <body>
        <ToastProvider>
          <AppShell>
            {children}
          </AppShell>
        </ToastProvider>
      </body>
    </html>
  );
}

