import { useCallback, useEffect, useRef } from 'react';
import { readerScroller } from './scroller';

interface UseChapterNavigationParams {
  contentCount: number;
  currentPage: number;
  currentOffset: number;
  updateCurrentPage: (page: number, offset: number) => void;
  isPagedMode: boolean;
  isInitialized: boolean;
  extensionId: string;
  id: string;
  chapterNumber: string;
}

export function useChapterNavigation({
  contentCount,
  currentPage,
  currentOffset,
  updateCurrentPage,
  isPagedMode,
  isInitialized,
  extensionId,
  id,
  chapterNumber,
}: UseChapterNavigationParams) {
  const lastSavedPageRef = useRef<number>(-1);
  const initialLoadDoneRef = useRef(false);
  const restoreAttemptsRef = useRef(0);
  const maxRestoreAttempts = 50;
  const errorLoggedRef = useRef(false);

  const restoreScrollPosition = useCallback(() => {
    if (contentCount === 0) return false;

    const targetPage =
      currentPage > 0 && currentPage < contentCount ? currentPage : 0;
    const targetElement = document.getElementById(`page-${targetPage}`);

    if (targetElement) {
      if (!isPagedMode) {
        targetElement.scrollIntoView({ behavior: 'instant', block: 'start' });
        if (currentOffset > 0) {
          const scroller = readerScroller();
          scroller.scrollTo({
            top: scroller.scrollTop + currentOffset,
            behavior: 'instant',
          });
        }
      }
      lastSavedPageRef.current = targetPage;
      restoreAttemptsRef.current = 0;
      initialLoadDoneRef.current = true;
      return true;
    }
    return false;
  }, [contentCount, currentPage, currentOffset, isPagedMode]);

  useEffect(() => {
    initialLoadDoneRef.current = false;
    lastSavedPageRef.current = -1;
    restoreAttemptsRef.current = 0;
    errorLoggedRef.current = false;
  }, [chapterNumber, id, extensionId]);

  useEffect(() => {
    if (contentCount > 0 && !initialLoadDoneRef.current && isInitialized) {
      const tryRestore = () => {
        if (restoreAttemptsRef.current >= maxRestoreAttempts) {
          initialLoadDoneRef.current = true;
          window.scrollTo({ top: 0, behavior: 'instant' });
          lastSavedPageRef.current = 0;
          updateCurrentPage(0, 0);
          return;
        }

        const success = restoreScrollPosition();
        if (success) return;

        restoreAttemptsRef.current++;
        setTimeout(tryRestore, 100);
      };

      setTimeout(tryRestore, 150);
    }
  }, [
    contentCount,
    currentPage,
    currentOffset,
    isInitialized,
    restoreScrollPosition,
    updateCurrentPage,
    maxRestoreAttempts,
    isPagedMode,
  ]);

  const findMostVisiblePage = useCallback(() => {
    const pageElements = document.querySelectorAll('[id^="page-"]');
    if (pageElements.length === 0) return -1;

    let mostVisibleIndex = 0;
    let maxVisibleArea = 0;

    for (let i = 0; i < pageElements.length; i++) {
      const rect = pageElements[i].getBoundingClientRect();
      const viewportHeight = window.innerHeight;
      const viewportWidth = window.innerWidth;

      const visibleTop = Math.max(0, rect.top);
      const visibleBottom = Math.min(viewportHeight, rect.bottom);
      const visibleLeft = Math.max(0, rect.left);
      const visibleRight = Math.min(viewportWidth, rect.right);

      const visibleWidth = Math.max(0, visibleRight - visibleLeft);
      const visibleHeight = Math.max(0, visibleBottom - visibleTop);
      const visibleArea = visibleWidth * visibleHeight;

      if (visibleArea > maxVisibleArea) {
        maxVisibleArea = visibleArea;
        mostVisibleIndex = i;
      }
    }

    return mostVisibleIndex;
  }, []);

  const getPageOffset = useCallback((pageIndex: number): number => {
    const element = document.getElementById(`page-${pageIndex}`);
    if (!element) return 0;
    const rect = element.getBoundingClientRect();
    return Math.max(0, -rect.top);
  }, []);

  const checkVisiblePage = useCallback(() => {
    if (!initialLoadDoneRef.current || contentCount === 0 || isPagedMode) return;

    const mostVisibleIndex = findMostVisiblePage();

    if (mostVisibleIndex !== -1 && mostVisibleIndex !== lastSavedPageRef.current) {
      lastSavedPageRef.current = mostVisibleIndex;
      const offset = getPageOffset(mostVisibleIndex);
      updateCurrentPage(mostVisibleIndex, offset);
    } else if (mostVisibleIndex !== -1) {
      const offset = getPageOffset(mostVisibleIndex);
      if (Math.abs(offset - currentOffset) > 20) {
        updateCurrentPage(mostVisibleIndex, offset);
      }
    }
  }, [findMostVisiblePage, getPageOffset, contentCount, currentOffset, isPagedMode, updateCurrentPage]);

  useEffect(() => {
    let scrollTimeout: number | null = null;
    const handleScroll = () => {
      if (scrollTimeout) {
        cancelAnimationFrame(scrollTimeout);
      }
      scrollTimeout = requestAnimationFrame(() => {
        checkVisiblePage();
      });
    };

    const scroller = readerScroller();
    scroller.addEventListener('scroll', handleScroll, { passive: true });
    window.addEventListener('scroll', handleScroll, { passive: true });

    return () => {
      scroller.removeEventListener('scroll', handleScroll);
      window.removeEventListener('scroll', handleScroll);
      if (scrollTimeout) {
        cancelAnimationFrame(scrollTimeout);
      }
    };
  }, [checkVisiblePage]);

  const handlePrevPage = () => {
    if (currentPage > 0) {
      const newPage = currentPage - 1;
      updateCurrentPage(newPage, 0);
      const element = document.getElementById(`page-${newPage}`);
      if (element) {
        element.scrollIntoView({ behavior: 'smooth', block: 'start' });
      }
    }
  };

  const handleNextPage = () => {
    if (currentPage < contentCount - 1) {
      const newPage = currentPage + 1;
      updateCurrentPage(newPage, 0);
      const element = document.getElementById(`page-${newPage}`);
      if (element) {
        element.scrollIntoView({ behavior: 'smooth', block: 'start' });
      }
    }
  };

  const scrollToTop = () => {
    const scroller = document.querySelector('main');
    if (scroller) {
      scroller.scrollTo({ top: 0, behavior: 'smooth' });
    } else {
      window.scrollTo({ top: 0, behavior: 'smooth' });
    }
    lastSavedPageRef.current = 0;
    updateCurrentPage(0, 0);
  };

  const scrollToBottom = () => {
    const scroller = document.querySelector('main');
    if (scroller) {
      scroller.scrollTo({ top: scroller.scrollHeight, behavior: 'smooth' });
    } else {
      window.scrollTo({ top: document.body.scrollHeight, behavior: 'smooth' });
    }
    const lastIndex = Math.max(0, contentCount - 1);
    lastSavedPageRef.current = lastIndex;
    updateCurrentPage(lastIndex, 0);
  };

  return {
    handlePrevPage,
    handleNextPage,
    scrollToTop,
    scrollToBottom,
    restoreScrollPosition,
    checkVisiblePage,
  };
}
