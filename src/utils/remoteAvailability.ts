function isLoopbackAddress(address: string): boolean {
  try {
    const hostname = new URL(address).hostname.toLowerCase().replace(/^\[|\]$/gu, '');
    return hostname === 'localhost'
      || hostname === 'localhost.'
      || hostname === '::1'
      || /^127(?:\.\d{1,3}){3}$/u.test(hostname);
  } catch {
    return false;
  }
}

export function hasOnlyLoopbackRemoteAddress(addresses: readonly string[]): boolean {
  return addresses.length > 0 && addresses.every(isLoopbackAddress);
}
