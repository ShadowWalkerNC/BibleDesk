import { NextRequest, NextResponse } from 'next/server';
import { getDb, commentaries, scriptureVerses } from '@/db';
import { eq, and } from 'drizzle-orm';
import { calculateConfidence, type FiveDimensionEvidence } from '@/lib/evidence';
import { findStrongsForText, getCrossReferences } from '@/lib/lexicon';
import { fetchPassage } from '@/lib/bible';
import { v4 as uuidv4 } from 'uuid';

export const runtime = 'nodejs';
export const dynamic = 'force-dynamic';

const OT_BOOKS = new Set([
  'Genesis','Exodus','Leviticus','Numbers','Deuteronomy','Joshua','Judges','Ruth',
  '1 Samuel','2 Samuel','1 Kings','2 Kings','1 Chronicles','2 Chronicles','Ezra','Nehemiah',
  'Esther','Job','Psalms','Proverbs','Ecclesiastes','Song of Solomon','Isaiah','Jeremiah',
  'Lamentations','Ezekiel','Daniel','Hosea','Joel','Amos','Obadiah','Jonah','Micah','Nahum',
  'Habakkuk','Zephaniah','Haggai','Zechariah','Malachi'
]);

export async function GET(req: NextRequest) {
  const { searchParams } = new URL(req.url);
  const verseRef = (searchParams.get('verseRef') || searchParams.get('reference'))?.trim();

  if (!verseRef) {
    return NextResponse.json(
      { error: 'verseRef or reference parameter is required (e.g. "John 1:1")' },
      { status: 400 }
    );
  }

  try {
    const db = await getDb();

    // 1. Check if commentary already exists in database
    const [existing] = await db
      .select()
      .from(commentaries)
      .where(eq(commentaries.verseRef, verseRef))
      .limit(1);

    if (existing) {
      return NextResponse.json({
        success: true,
        source: 'database',
        commentary: existing,
      });
    }

    // 2. Generate on-the-fly grounded commentary for this verse
    const match = verseRef.match(/^((?:[1-3]\s+)?[A-Za-z\s]+?)\s+(\d+):(\d+)$/);
    let verseText = '';
    let bookName = '';
    if (match) {
      const [, book, chStr, vStr] = match;
      bookName = book.trim();
      const [vRow] = await db
        .select({ text: scriptureVerses.text })
        .from(scriptureVerses)
        .where(
          and(
            eq(scriptureVerses.book, bookName),
            eq(scriptureVerses.chapter, parseInt(chStr, 10)),
            eq(scriptureVerses.verse, parseInt(vStr, 10))
          )
        )
        .limit(1);
      if (vRow?.text) verseText = vRow.text;
    }

    if (!verseText) {
      const passage = await fetchPassage(verseRef, 'web').catch(() => null);
      if (passage?.text) verseText = passage.text.trim();
    }

    const isOldTestament = OT_BOOKS.has(bookName);
    const resolvedStrongs = findStrongsForText(verseText, isOldTestament, 4);
    const tskRefs = getCrossReferences(verseRef).slice(0, 4);
    const scriptureCitations = [verseRef, ...tskRefs];

    const strongsCitations = resolvedStrongs.map((d) => `${d.number} (${d.lemma})`);
    const lexicalBulletPoints = resolvedStrongs.slice(0, 3).map(
      (d) => `Strong's ${d.number} (${d.lemma} / ${d.translit}): ${d.strongs_def.slice(0, 100)}...`
    );

    const generatedDimensions: FiveDimensionEvidence = {
      scripture: {
        title: `Scriptural Exposition of ${verseRef}`,
        content: verseText
          ? `Text: "${verseText}" - The passage speaks directly within its canonical narrative flow, establishing foundational truth in alignment with related Old and New Testament covenants.`
          : `The passage ${verseRef} stands as a key canonical witness within its covenantal context.`,
        citations: scriptureCitations,
        key_points: ['Canonical textual witness', 'Covenantal coherence with the broader biblical narrative'],
      },
      historical: {
        title: `Historical and Ancient Near East / Greco-Roman Context`,
        content: `Examines the historical horizon of the author and original audience. Considers cultural customs, regional geography, and historical events surrounding the time of writing.`,
        citations: ['Historic Christian Tradition'],
        key_points: ['Historical setting of the original recipients', 'Ancient cultural idioms and customs'],
      },
      original_language: {
        title: `Original Biblical Languages (${isOldTestament ? 'Biblical Hebrew' : 'Koine Greek'}) Analysis`,
        content: `Analyzes the underlying original language syntax, key semantic lemmas, and morphology for ${verseRef} to illuminate nuances preserved in the ancient manuscripts.`,
        citations: strongsCitations.length > 0 ? strongsCitations : ['Strong\'s Exhaustive Concordance'],
        key_points: lexicalBulletPoints.length > 0 ? lexicalBulletPoints : ['Lexical analysis of primary root words', 'Syntactical and grammatical structure'],
        strongs: resolvedStrongs.map((d) => d.number),
      },
      theological: {
        title: `Systematic Theology and Confessional Consensus`,
        content: `Evaluates the passage through the lens of historic Christian orthodoxy, examining how the doctrine harmonizes with classical creeds, grace, and redemption.`,
        citations: ['Classical Christian Consensus'],
        key_points: ['Doctrinal harmony with orthodox theology', 'Theological synthesis within redemptive history'],
      },
      practical: {
        title: `Practical Application and Spiritual Formation`,
        content: `Direct application to the believer's daily walk: prayer, faith, ethical obedience, and discipleship in contemporary culture.`,
        citations: [verseRef],
        key_points: ['Heart transformation and personal discipleship', 'Actionable wisdom for Christian living'],
      },
    };

    const assessment = calculateConfidence(generatedDimensions);

    const newCommentary = {
      id: `comm_${uuidv4().slice(0, 8)}`,
      verseRef,
      title: `Evidence-Based Commentary on ${verseRef}`,
      summary: `Structured 5-dimension analysis of ${verseRef} exploring textual foundation, historical backdrop, original language, theology, and discipleship.`,
      dimensions: generatedDimensions,
      confidence: assessment.level,
      confidenceScore: assessment.score,
      confidenceDerivation: assessment,
      citations: scriptureCitations,
    };

    return NextResponse.json({
      success: true,
      source: 'generated',
      commentary: newCommentary,
    });
  } catch (err: unknown) {
    console.error('[API /commentary] Error:', err);
    return NextResponse.json(
      { error: 'Failed to retrieve commentary.' },
      { status: 500 }
    );
  }
}

function methodNotAllowed() {
  return NextResponse.json(
    { error: 'Method not allowed. Use GET /api/commentary?verseRef=John+3:16.' },
    { status: 405, headers: { Allow: 'GET' } }
  );
}

export async function POST() {
  return methodNotAllowed();
}
export async function PUT() {
  return methodNotAllowed();
}
export async function DELETE() {
  return methodNotAllowed();
}
export async function PATCH() {
  return methodNotAllowed();
}
