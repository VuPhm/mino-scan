/**
 * Local binary blob storage backed by OPFS (Origin Private File System),
 * with automatic fallback to an IndexedDB `blobs` store when OPFS is unavailable
 * (e.g. older browsers or restricted private browsing contexts).
 */

const BLOB_DB_NAME = 'minoscan_blobs_fallback';
const BLOB_STORE_NAME = 'blobs';

let cachedDirPromise: Promise<FileSystemDirectoryHandle | null> | null = null;

async function getOpfsDir(): Promise<FileSystemDirectoryHandle | null> {
  if (cachedDirPromise) return cachedDirPromise;
  cachedDirPromise = (async () => {
    try {
      if (typeof navigator === 'undefined' || !navigator.storage?.getDirectory) {
        return null;
      }
      const root = await navigator.storage.getDirectory();
      return await root.getDirectoryHandle('minoscan', { create: true });
    } catch {
      return null;
    }
  })();
  return cachedDirPromise;
}

function openBlobDb(): Promise<IDBDatabase> {
  return new Promise((resolve, reject) => {
    const req = indexedDB.open(BLOB_DB_NAME, 1);
    req.onupgradeneeded = () => {
      const db = req.result;
      if (!db.objectStoreNames.contains(BLOB_STORE_NAME)) {
        db.createObjectStore(BLOB_STORE_NAME);
      }
    };
    req.onsuccess = () => resolve(req.result);
    req.onerror = () => reject(req.error);
  });
}

function safeKey(key: string): string {
  return key.replace(/[^a-zA-Z0-9._-]/g, '_');
}

export async function putBinaryBlob(key: string, data: Uint8Array): Promise<void> {
  const filename = safeKey(key);
  const dir = await getOpfsDir();
  if (dir) {
    try {
      const fileHandle = await dir.getFileHandle(filename, { create: true });
      const writable = await fileHandle.createWritable();
      await writable.write(new Uint8Array(data));
      await writable.close();
      return;
    } catch {
      // Fallback below if OPFS write fails (e.g. quota or Safari quirk)
    }
  }

  const db = await openBlobDb();
  await new Promise<void>((resolve, reject) => {
    const tx = db.transaction(BLOB_STORE_NAME, 'readwrite');
    tx.objectStore(BLOB_STORE_NAME).put(new Uint8Array(data), filename);
    tx.oncomplete = () => resolve();
    tx.onerror = () => reject(tx.error);
  });
}

export async function getBinaryBlob(key: string): Promise<Uint8Array | null> {
  const filename = safeKey(key);
  const dir = await getOpfsDir();
  if (dir) {
    try {
      const fileHandle = await dir.getFileHandle(filename, { create: false });
      const file = await fileHandle.getFile();
      const buf = await file.arrayBuffer();
      return new Uint8Array(buf);
    } catch {
      // Fall through to IndexedDB fallback in case it was written there
    }
  }

  const db = await openBlobDb();
  return new Promise<Uint8Array | null>((resolve, reject) => {
    const tx = db.transaction(BLOB_STORE_NAME, 'readonly');
    const req = tx.objectStore(BLOB_STORE_NAME).get(filename);
    req.onsuccess = () => {
      const result = req.result;
      if (result instanceof Uint8Array) {
        resolve(result);
      } else if (result instanceof ArrayBuffer) {
        resolve(new Uint8Array(result));
      } else {
        resolve(null);
      }
    };
    req.onerror = () => reject(req.error);
  });
}

export async function deleteBinaryBlob(key: string): Promise<void> {
  const filename = safeKey(key);
  const dir = await getOpfsDir();
  if (dir) {
    try {
      await dir.removeEntry(filename);
    } catch {
      // Ignore if absent
    }
  }

  try {
    const db = await openBlobDb();
    await new Promise<void>((resolve, reject) => {
      const tx = db.transaction(BLOB_STORE_NAME, 'readwrite');
      tx.objectStore(BLOB_STORE_NAME).delete(filename);
      tx.oncomplete = () => resolve();
      tx.onerror = () => reject(tx.error);
    });
  } catch {
    // Ignore cleanup errors
  }
}

export async function isOpfsSupported(): Promise<boolean> {
  return (await getOpfsDir()) !== null;
}
