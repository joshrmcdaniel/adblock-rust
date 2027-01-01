// Only the browser services used by PageStore. Keep uBO's filtering engines intact.
const services = {
    './vapi-contexts.js': 'export const getTopURL = () => globalThis.topURL',
    './contextmenu.js': 'export default {}',
    './logger.js': 'export default {enabled:true}',
    './background.js': 'export default globalThis.background',
};

export function resolve(specifier, context, next) {
    if (context.parentURL?.endsWith('/js/pagestore.js') && Object.hasOwn(services, specifier)) {
        return { shortCircuit: true, url: 'data:text/javascript,' + encodeURIComponent(services[specifier]) };
    }
    return next(specifier, context);
}
