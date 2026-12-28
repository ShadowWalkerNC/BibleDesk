import { NextRequest, NextResponse } from 'next/server';
export const dynamic = 'force-dynamic';
export async function POST(_req: NextRequest) { return NextResponse.json({ success: false, error: 'This legacy service is no longer available.' }, { status: 410, headers: { 'Cache-Control': 'no-store' } }); }
export async function GET(_req: NextRequest) { return NextResponse.json({ success: false, error: 'This legacy service is no longer available.' }, { status: 410, headers: { 'Cache-Control': 'no-store' } }); }
