import { PsychoSession, type PsychoRequest } from "../utils/psychoEngine";

const scope = self as unknown as { onmessage: ((event: MessageEvent<PsychoRequest>) => void) | null; postMessage(message: unknown, transfer: Transferable[]): void };
const session = new PsychoSession();
scope.onmessage = event => {
  const picture = session.compute(event.data);
  scope.postMessage(picture, [picture.pixels]);
};
