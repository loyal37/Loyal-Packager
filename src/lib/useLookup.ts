import { useEffect, useRef, useState } from "react";
import type { Lookup } from "../types/packager";

// Include every input in the key. A completed request can only populate its own view.
export function useLookup<T>(key: string | null, request: () => Promise<T>, delay = 0): Lookup<T> {
  const fetcher = useRef(request);
  fetcher.current = request;
  const [result, setResult] = useState<{ key: string; data?: T; error?: string }>();
  useEffect(() => {
    if (key === null) return;
    let live = true;
    const fetch = fetcher.current;
    const timer = window.setTimeout(() => {
      fetch().then(
        (data) => { if (live) setResult({ key, data }); },
        (error: unknown) => { if (live) setResult({ key, error: String(error) }); },
      );
    }, delay);
    return () => { live = false; clearTimeout(timer); };
  }, [key, delay]);
  return result && result.key === key ? { ...result, loading: false } : { loading: key !== null };
}
