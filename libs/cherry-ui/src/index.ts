/**
 * SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */

/**
 * cherry-ui: the shadcn (Base UI) component registry rendered by Cherry's SDUI
 * binder. `registry` maps catalogue slugs to renderers; `ViewReloadProvider`
 * lets composite components reload the current view; the shadcn primitives are
 * re-exported so an app can also use them for its own chrome.
 */

export { registry } from './registry';
export { ViewReloadProvider, useViewReload } from './view';
export type { ViewReload } from './view';

export { cn } from './lib/utils';

export { Button, buttonVariants } from './components/ui/button';
export {
  Card,
  CardAction,
  CardContent,
  CardDescription,
  CardFooter,
  CardHeader,
  CardTitle,
} from './components/ui/card';
export { Input } from './components/ui/input';
export { Label } from './components/ui/label';
export {
  Table,
  TableBody,
  TableCaption,
  TableCell,
  TableFooter,
  TableHead,
  TableHeader,
  TableRow,
} from './components/ui/table';
