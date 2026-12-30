import release from '../../docs/windows-1.0.1.json';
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
  metadataBase: new URL(process.env.NEXT_PUBLIC_APP_URL || 'https://bibledesk.up.railway.app'),
  title:       'BibleDesk — Calm, Offline-First Scripture Study',
  description: `Read WEB Classic offline with BibleDesk ${release.version} for Windows x64 or open the guest web reader.`,
  keywords:    ['Bible study', 'Bible reader', 'offline Bible', 'ASV', 'WEB', 'scripture', 'reading plans'],
  authors:     [{ name: 'BibleDesk' }],
  manifest:    '/manifest.json',
  icons: { icon: '/favicon.ico', apple: '/apple-touch-icon.png' },
  appleWebApp: {
    capable: true,
    title: 'BibleDesk',
    statusBarStyle: 'black-translucent',
  },
  openGraph: {
    title:       'BibleDesk — Calm, Offline-First Scripture Study',
    description: 'Read WEB Classic offline on Windows. Four additional editions are available in Setup.',
    type:        'website',
    images:      [{ url: '/brand/open-graph.png', width: 1200, height: 630, alt: 'BibleDesk' }],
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

