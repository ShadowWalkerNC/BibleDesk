import Link from 'next/link';
import type { Metadata } from 'next';
export const metadata: Metadata = { title: 'Historical study link - BibleDesk', robots: { index: false, follow: false } };
export default function SharePage() {
  return <main className="container"><h1>Historical study link</h1><p>Legacy generated study links are no longer served. Existing stored records have not been deleted.</p><Link href="/bible">Open Scripture reader</Link></main>;
}
