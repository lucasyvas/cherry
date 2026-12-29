/**
 * SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */

/**
 * Cherry's A2UI v1.0 React catalog: the 22 renderable components of the
 * canonical demo `catalogue.json`, implemented with shadcn (Base UI) primitives and the
 * official `@a2ui/react` component factory. A2UI owns binding, lists, actions,
 * and state; these implementations are ordinary presentational React
 * components.
 */

import { Fragment, type ReactNode } from 'react';
import { z } from 'zod';
import type { VariantProps } from 'class-variance-authority';
import { createComponentImplementation, type ReactCatalogComponent } from '@a2ui/react';
import { Catalog } from '@a2ui/web_core';
import { CommonSchemas } from '@a2ui/web_core/v1_0';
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

type ButtonVariant = NonNullable<VariantProps<typeof buttonVariants>['variant']>;
type ButtonSize = NonNullable<VariantProps<typeof buttonVariants>['size']>;

type BuildChild = (id: string, basePath?: string) => ReactNode;

const BUTTON_VARIANTS = [
  'default',
  'outline',
  'ghost',
  'destructive',
  'secondary',
  'link',
] as const satisfies readonly ButtonVariant[];

const BUTTON_SIZES = [
  'default',
  'xs',
  'sm',
  'lg',
  'icon',
  'icon-xs',
  'icon-sm',
  'icon-lg',
] as const satisfies readonly ButtonSize[];

const DynamicString = CommonSchemas.DynamicString;
const DynamicNumber = CommonSchemas.DynamicNumber;
const Children = CommonSchemas.ChildList.optional();
const Action = CommonSchemas.Action;

/** A child token normalized to its id and optional template data path. */
interface ChildRef {
  id: string;
  basePath?: string;
}

/** Normalize one A2UI resolved child token, or `null` if it is not a child. */
function childRef(child: unknown): ChildRef | null {
  if (typeof child === 'string') {
    return { id: child };
  }

  if (child === null || typeof child !== 'object' || !('id' in child)) {
    return null;
  }

  const ref = child as { id: unknown; basePath?: unknown };

  if (typeof ref.id !== 'string') {
    return null;
  }

  return {
    id: ref.id,
    basePath: typeof ref.basePath === 'string' ? ref.basePath : undefined,
  };
}

/**
 * Render an A2UI child list (static or template-expanded). A2UI resolves child
 * properties to tokens: component ids, or `{ id, basePath }` references for
 * template instances whose data scope differs from the parent.
 */
function renderChildren(children: unknown, buildChild: BuildChild): ReactNode {
  if (!Array.isArray(children)) {
    return null;
  }

  return children.map((child, index) => {
    const ref = childRef(child);

    if (ref === null) {
      return null;
    }

    return (
      <Fragment key={index}>{buildChild(ref.id, ref.basePath)}</Fragment>
    );
  });
}

const Screen = createComponentImplementation(
  {
    name: 'screen',
    allowedParents: ['Surface'],
    schema: z.object({
      title: DynamicString.optional(),
      children: Children,
    }),
  },
  ({ props, buildChild }) => (
    <div className="flex flex-col gap-6">
      {props.title !== undefined && props.title !== '' && (
        <h1 className="text-2xl font-semibold tracking-tight">{props.title}</h1>
      )}
      {renderChildren(props.children, buildChild)}
    </div>
  ),
);

const Text = createComponentImplementation(
  {
    name: 'text',
    schema: z.object({
      text: DynamicString,
    }),
  },
  ({ props }) => <p className="text-sm text-muted-foreground">{props.text}</p>,
);

const Grid = createComponentImplementation(
  {
    name: 'grid',
    schema: z.object({
      columns: DynamicNumber.optional(),
      children: Children,
    }),
  },
  ({ props, buildChild }) => (
    <div
      className="grid gap-4"
      style={{
        gridTemplateColumns: `repeat(${typeof props.columns === 'number' ? props.columns : 2}, minmax(0, 1fr))`,
      }}
    >
      {renderChildren(props.children, buildChild)}
    </div>
  ),
);

const Filter = createComponentImplementation(
  {
    name: 'filter',
    schema: z.object({
      param: z.string(),
      label: DynamicString,
      placeholder: DynamicString.optional(),
      value: DynamicString.optional(),
      action: Action.optional(),
    }),
  },
  ({ props }) => (
    <form
      className="flex items-center gap-2"
      onSubmit={(event) => {
        event.preventDefault();
        void props.action?.();
      }}
    >
      <Input
        className="max-w-xs"
        value={props.value ?? ''}
        onChange={(event) => props.setValue?.(event.target.value)}
        placeholder={props.placeholder ?? ''}
      />
      <Button type="submit" variant="secondary">
        {props.label}
      </Button>
    </form>
  ),
);

const ButtonComponent = createComponentImplementation(
  {
    name: 'button',
    schema: z.object({
      label: DynamicString,
      variant: z.enum(BUTTON_VARIANTS).optional(),
      size: z.enum(BUTTON_SIZES).optional(),
    }),
  },
  ({ props }) => {
    const variant = props.variant as ButtonVariant | undefined;
    const size = props.size as ButtonSize | undefined;

    return (
      <Button variant={variant} size={size}>
        {props.label}
      </Button>
    );
  },
);

const InputComponent = createComponentImplementation(
  {
    name: 'input',
    schema: z.object({
      placeholder: DynamicString.optional(),
      value: DynamicString.optional(),
    }),
  },
  ({ props }) => (
    <Input
      placeholder={props.placeholder ?? ''}
      value={props.value ?? ''}
      onChange={(event) => props.setValue?.(event.target.value)}
    />
  ),
);

const LabelComponent = createComponentImplementation(
  {
    name: 'label',
    schema: z.object({
      text: DynamicString,
    }),
  },
  ({ props }) => <Label>{props.text}</Label>,
);

const CardComponent = createComponentImplementation(
  {
    name: 'card',
    schema: z.object({
      size: z.enum(['default', 'sm']).optional(),
      children: Children,
    }),
  },
  ({ props, buildChild }) => {
    const size = props.size as 'default' | 'sm' | undefined;

    return (
      <Card size={size === 'sm' ? 'sm' : 'default'}>
        {renderChildren(props.children, buildChild)}
      </Card>
    );
  },
);

const CardHeaderComponent = createComponentImplementation(
  {
    name: 'card_header',
    schema: z.object({
      children: Children,
    }),
  },
  ({ props, buildChild }) => <CardHeader>{renderChildren(props.children, buildChild)}</CardHeader>,
);

const CardTitleComponent = createComponentImplementation(
  {
    name: 'card_title',
    schema: z.object({
      text: DynamicString.optional(),
      children: Children,
    }),
  },
  ({ props, buildChild }) => (
    <CardTitle>
      {props.text !== undefined && props.text !== ''
        ? props.text
        : renderChildren(props.children, buildChild)}
    </CardTitle>
  ),
);

const CardDescriptionComponent = createComponentImplementation(
  {
    name: 'card_description',
    schema: z.object({
      text: DynamicString.optional(),
      children: Children,
    }),
  },
  ({ props, buildChild }) => (
    <CardDescription>
      {props.text !== undefined && props.text !== ''
        ? props.text
        : renderChildren(props.children, buildChild)}
    </CardDescription>
  ),
);

const CardActionComponent = createComponentImplementation(
  {
    name: 'card_action',
    schema: z.object({
      children: Children,
    }),
  },
  ({ props, buildChild }) => <CardAction>{renderChildren(props.children, buildChild)}</CardAction>,
);

const CardContentComponent = createComponentImplementation(
  {
    name: 'card_content',
    schema: z.object({
      children: Children,
    }),
  },
  ({ props, buildChild }) => (
    <CardContent>{renderChildren(props.children, buildChild)}</CardContent>
  ),
);

const CardFooterComponent = createComponentImplementation(
  {
    name: 'card_footer',
    schema: z.object({
      children: Children,
    }),
  },
  ({ props, buildChild }) => <CardFooter>{renderChildren(props.children, buildChild)}</CardFooter>,
);

const TableComponent = createComponentImplementation(
  {
    name: 'table',
    schema: z.object({
      children: Children,
    }),
  },
  ({ props, buildChild }) => <Table>{renderChildren(props.children, buildChild)}</Table>,
);

const TableHeaderComponent = createComponentImplementation(
  {
    name: 'table_header',
    schema: z.object({
      children: Children,
    }),
  },
  ({ props, buildChild }) => (
    <TableHeader>{renderChildren(props.children, buildChild)}</TableHeader>
  ),
);

const TableBodyComponent = createComponentImplementation(
  {
    name: 'table_body',
    schema: z.object({
      children: Children,
    }),
  },
  ({ props, buildChild }) => <TableBody>{renderChildren(props.children, buildChild)}</TableBody>,
);

const TableFooterComponent = createComponentImplementation(
  {
    name: 'table_footer',
    schema: z.object({
      children: Children,
    }),
  },
  ({ props, buildChild }) => (
    <TableFooter>{renderChildren(props.children, buildChild)}</TableFooter>
  ),
);

const TableRowComponent = createComponentImplementation(
  {
    name: 'table_row',
    schema: z.object({
      children: Children,
    }),
  },
  ({ props, buildChild }) => <TableRow>{renderChildren(props.children, buildChild)}</TableRow>,
);

const TableHeadComponent = createComponentImplementation(
  {
    name: 'table_head',
    schema: z.object({
      text: DynamicString,
    }),
  },
  ({ props }) => <TableHead>{props.text}</TableHead>,
);

const TableCellComponent = createComponentImplementation(
  {
    name: 'table_cell',
    schema: z.object({
      text: DynamicString,
    }),
  },
  ({ props }) => <TableCell>{props.text}</TableCell>,
);

const TableCaptionComponent = createComponentImplementation(
  {
    name: 'table_caption',
    schema: z.object({
      children: Children,
    }),
  },
  ({ props, buildChild }) => (
    <TableCaption>{renderChildren(props.children, buildChild)}</TableCaption>
  ),
);

/** Every component implementation in Cherry's A2UI catalog. */
export const cherryComponents: ReactCatalogComponent[] = [
  Screen,
  Text,
  Grid,
  Filter,
  ButtonComponent,
  InputComponent,
  LabelComponent,
  CardComponent,
  CardHeaderComponent,
  CardTitleComponent,
  CardDescriptionComponent,
  CardActionComponent,
  CardContentComponent,
  CardFooterComponent,
  TableComponent,
  TableHeaderComponent,
  TableBodyComponent,
  TableFooterComponent,
  TableRowComponent,
  TableHeadComponent,
  TableCellComponent,
  TableCaptionComponent,
];

/**
 * Build the Cherry A2UI v1.0 catalog for a surface's pinned catalog id. The
 * server pins each seeded catalog to `urn:cherry:catalog:<components-id>`,
 * which the materialized surface carries as `catalogId`.
 */
export function createCherryCatalog(catalogId: string): Catalog<ReactCatalogComponent> {
  return new Catalog<ReactCatalogComponent>(catalogId, '1.0', cherryComponents);
}
