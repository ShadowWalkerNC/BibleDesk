// Retired on every deployment. A public build flag is never admin authority.
export function GET() {
  return Response.json({ success: false, error: 'Method not allowed.' }, { status: 405, headers: { Allow: 'POST' } });
}

export function POST() {
  return Response.json({ success: false, error: 'Browser maintenance is disabled.' }, { status: 410 });
}
