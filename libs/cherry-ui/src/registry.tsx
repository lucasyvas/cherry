/**
 * SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */

/**
 * The SDUI registry: maps the bound catalogue's component slugs to shadcn
 * (Base UI) renderers. Behavior lives here — a node only carries `type`,
 * `props`, `bind`, and `children`, so component authors write a normal React
 * component and never see a store key.
 *
 * The registry is typed against `catalogue.json`, so a seeded slug without a
 * renderer (or a renderer without a slug) fails `tsc`.
 */

import { useState } from 'react';
import type { VariantProps } from 'class-variance-authority';
import type { Bound, ComponentsRenderer, PlanValue, Scalar } from 'cherry-sdk-react';
import { scalar } from 'cherry-sdk-react';
import catalogue from '../catalogue.json';
import { Button, buttonVariants } from './components/ui/button';
import {
  Card,
  CardAction,
  CardContent,
  CardDescription,
  CardFooter,
  CardHeader,
  CardTitle,
} from './components/ui/card';
import { Input } from './components/ui/input';
import { Label } from './components/ui/label';
import {
  Table,
  TableBody,
  TableCaption,
  TableCell,
  TableFooter,
  TableHead,
  TableHeader,
  TableRow,
} from './components/ui/table';
import { useViewReload } from './view';

/** The catalogue's component slugs, derived from the seeded document. */
type CatalogueSlug = keyof typeof catalogue.components;

/** The `button` variant/size unions, derived from its cva definition. */
type ButtonVariant = VariantProps<typeof buttonVariants>['variant'];
type ButtonSize = VariantProps<typeof buttonVariants>['size'];

/** The value for a prop: a bound store value when present, else its scalar. */
function propValue(
  props: Record<string, PlanValue>,
  bound: Bound,
  name: string,
): Scalar | undefined {
  const entry = bound[name];

  if (entry !== undefined) {
    // Store state is scalar by schema; the binder only resolves scalars.
    return entry.value as Scalar;
  }

  return scalar(props[name]);
}

/** A string prop's value, or `''`. */
function stringProp(props: Record<string, PlanValue>, bound: Bound, name: string): string {
  const primitive = propValue(props, bound, name);
  return primitive === undefined ? '' : String(primitive);
}

/** A number prop's value, or `fallback`. */
function numberProp(
  props: Record<string, PlanValue>,
  bound: Bound,
  name: string,
  fallback: number,
): number {
  const primitive = propValue(props, bound, name);
  return typeof primitive === 'number' ? primitive : fallback;
}

/** A text input, bound to a store key when `value` is bound. */
const InputRenderer: ComponentsRenderer = ({ props, bound }) => {
  const entry = bound['value'];
  const value = entry !== undefined ? entry.value : scalar(props['value']);

  return (
    <Input
      placeholder={stringProp(props, bound, 'placeholder')}
      value={value === undefined || value === null ? '' : String(value)}
      onChange={(event) => entry?.set(event.target.value)}
    />
  );
};

/** A filter bar: submit reloads the saved view with the named query parameter. */
const FilterRenderer: ComponentsRenderer = ({ props, bound }) => {
  const { viewId, reload } = useViewReload();
  const [value, setValue] = useState('');
  const param = stringProp(props, bound, 'param');

  const submit = () => {
    if (viewId !== null && param !== '') {
      reload({ [param]: value });
    }
  };

  return (
    <form
      className="flex items-center gap-2"
      onSubmit={(event) => {
        event.preventDefault();
        submit();
      }}
    >
      <Input
        className="max-w-xs"
        value={value}
        onChange={(event) => setValue(event.target.value)}
        placeholder={stringProp(props, bound, 'placeholder')}
      />
      <Button type="submit" variant="secondary">
        {stringProp(props, bound, 'label')}
      </Button>
    </form>
  );
};

/** The catalogue slugs, in the same shape the binder consumes. */
export const registry: Record<CatalogueSlug, ComponentsRenderer> &
  Record<string, ComponentsRenderer> = {
  screen: ({ props, bound, children }) => {
    const title = stringProp(props, bound, 'title');

    return (
      <div className="flex flex-col gap-6">
        {title !== '' && <h1 className="text-2xl font-semibold tracking-tight">{title}</h1>}
        {children}
      </div>
    );
  },

  text: ({ props, bound }) => (
    <p className="text-sm text-muted-foreground">{stringProp(props, bound, 'text')}</p>
  ),

  grid: ({ props, bound, children }) => (
    <div
      className="grid gap-4"
      style={{ gridTemplateColumns: `repeat(${numberProp(props, bound, 'columns', 2)}, minmax(0, 1fr))` }}
    >
      {children}
    </div>
  ),

  filter: FilterRenderer,

  button: ({ props, bound }) => {
    const variant = stringProp(props, bound, 'variant');
    const size = stringProp(props, bound, 'size');

    return (
      <Button
        variant={variant === '' ? undefined : (variant as ButtonVariant)}
        size={size === '' ? undefined : (size as ButtonSize)}
      >
        {stringProp(props, bound, 'label')}
      </Button>
    );
  },

  input: InputRenderer,
  label: ({ props, bound }) => <Label>{stringProp(props, bound, 'text')}</Label>,

  card: ({ props, bound, children }) => {
    const size = stringProp(props, bound, 'size');

    return <Card size={size === 'sm' ? 'sm' : 'default'}>{children}</Card>;
  },
  card_header: ({ children }) => <CardHeader>{children}</CardHeader>,
  card_title: ({ props, bound, children }) => {
    const text = stringProp(props, bound, 'text');

    return <CardTitle>{text !== '' ? text : children}</CardTitle>;
  },
  card_description: ({ props, bound, children }) => {
    const text = stringProp(props, bound, 'text');

    return <CardDescription>{text !== '' ? text : children}</CardDescription>;
  },
  card_action: ({ children }) => <CardAction>{children}</CardAction>,
  card_content: ({ children }) => <CardContent>{children}</CardContent>,
  card_footer: ({ children }) => <CardFooter>{children}</CardFooter>,

  table: ({ children }) => <Table>{children}</Table>,
  table_header: ({ children }) => <TableHeader>{children}</TableHeader>,
  table_body: ({ children }) => <TableBody>{children}</TableBody>,
  table_footer: ({ children }) => <TableFooter>{children}</TableFooter>,
  table_row: ({ children }) => <TableRow>{children}</TableRow>,
  table_head: ({ props, bound }) => <TableHead>{stringProp(props, bound, 'text')}</TableHead>,
  table_cell: ({ props, bound }) => <TableCell>{stringProp(props, bound, 'text')}</TableCell>,
  table_caption: ({ children }) => <TableCaption>{children}</TableCaption>,
};
