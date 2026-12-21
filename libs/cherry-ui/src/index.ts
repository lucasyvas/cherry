/**
 * SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */

/**
 * cherry-ui: shadcn (Base UI) components for Cherry's A2UI catalog. The
 * catalog implementation and its design tokens are exported; app chrome can
 * also use the shadcn primitives directly.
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
