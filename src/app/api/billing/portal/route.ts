import { NextResponse } from 'next/server';

export async function POST() {
  return NextResponse.json(
    {
      success: false,
      error: 'BibleDesk is 100% free with BYOK; the billing portal is disabled.',
    },
    { status: 410 }
  );
}
