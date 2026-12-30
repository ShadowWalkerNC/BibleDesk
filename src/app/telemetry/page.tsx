import webPackage from '../../../package.json';
import FeedbackForm from '../feedback/FeedbackForm';

export default function TelemetryPage() {
  return <FeedbackForm telemetry webVersion={webPackage.version} />;
}
