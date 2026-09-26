/**
 * SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */

/**
 * The React binder: a registry maps components names to React components, and
 * `SduiView` walks the render plan, resolving each node's slug through the
 * registry. Behavior is entirely the registered components's concern; the store
 * scope binding is wired here from the plan's `bind` map.
 */

import { createContext, useContext, useEffect, useReducer, type ReactNode } from 'react';
import { CHERRY_STORE, type PlanNode, type PlanValue } from 'cherry-sdk-js';
import { CherryStore, useStoreScope } from './store';

/** A node's resolved bindings, keyed by prop name. */
export type Bound = Record<string, { value: unknown; set: (value: unknown) => void }>;

/** A registered components: receives the node's props, bindings, and children. */
export type ComponentsRenderer = (props: {
  props: Record<string, PlanValue>;
  bound: Bound;
  children?: ReactNode;
}) => ReactNode;

const RegistryContext = createContext<Record<string, ComponentsRenderer>>({});

/** Identity helper, for type inference when defining a components map. */
export function defineComponents(renderer: ComponentsRenderer): ComponentsRenderer {
  return renderer;
}

/** Provide the components registry to a subtree. `CherryStore` is always present. */
export function SduiProvider({
  components,
  children,
}: {
  components: Record<string, ComponentsRenderer>;
  children: ReactNode;
}) {
  const registry = { ...components, [CHERRY_STORE]: CherryStore };

  return <RegistryContext.Provider value={registry}>{children}</RegistryContext.Provider>;
}

/** The registry in scope. */
export function useRegistry(): Record<string, ComponentsRenderer> {
  return useContext(RegistryContext);
}

/** Render a plan node (and, recursively, its children) through the registry. */
export function SduiView({ node }: { node: PlanNode }) {
  const registry = useRegistry();
  const bound = useBoundProps(node);

  const children = node.children.map((child, index) => (
    <SduiView key={index} node={child} />
  ));

  const Renderer = registry[node.type];

  if (Renderer === undefined) {
    return <div data-sdui-unknown={node.type}>Unknown components: {node.type}</div>;
  }

  return (
    <Renderer props={node.props} bound={bound}>
      {children}
    </Renderer>
  );
}

/**
 * Resolve a node's `bind` map into values and setters. All keys are subscribed
 * in one effect, keeping the hook set fixed.
 */
function useBoundProps(node: PlanNode): Bound {
  const store = useStoreScope();
  const bind = node.bind;
  const [, rerender] = useReducer((version: number) => version + 1, 0);

  useEffect(() => {
    if (store === null || bind === undefined) {
      return;
    }

    const subscriptions = Object.values(bind).map((key) => store.subscribe(key, rerender));

    return () => {
      for (const unsubscribe of subscriptions) {
        unsubscribe();
      }
    };
  }, [store, bind, rerender]);

  if (store === null || bind === undefined) {
    return {};
  }

  const bound: Bound = {};

  for (const [prop, key] of Object.entries(bind)) {
    bound[prop] = { value: store.get(key), set: (value) => store.set(key, value) };
  }

  return bound;
}
