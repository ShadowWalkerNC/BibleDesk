import webPackage from '../../../package.json';
import FeedbackForm from './FeedbackForm';

export default function FeedbackPage() {
  return <FeedbackForm webVersion={webPackage.version} />;
}
