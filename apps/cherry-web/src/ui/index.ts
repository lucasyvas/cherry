/**
 * SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */

/**
 * Reference A2UI catalog and UI kit: shadcn (Base UI) components, the catalog
 * factory, and design tokens for Cherry's 22-component A2UI catalog. Everything
 * needed to copy or adapt the example lives in this directory; `catalogue.json`
 * is symlinked to the canonical fixture in `apps/cherry-web/fixtures/demo`.
 * App chrome can also use the shadcn primitives directly.
 */

export { createCherryCatalog, cherryComponents } from './registry';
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
export { Select } from './components/ui/select';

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
