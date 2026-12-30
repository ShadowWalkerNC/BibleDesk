import webPackage from '../../../../package.json';
import { NextResponse } from 'next/server';

export const dynamic = 'force-dynamic';

export async function GET() {
  return NextResponse.json(
    {
      status: 'ok',
      service: 'bibledesk',
      timestamp: new Date().toISOString(),
      uptime: process.uptime(),
      version: webPackage.version,
    },
    {
      status: 200,
      headers: {
        'Cache-Control': 'no-store, max-age=0',
      },
    }
  );
}
