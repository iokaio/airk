// SPDX-License-Identifier: Apache-2.0
using System.Text.Json;
using System.Text.RegularExpressions;
using Microsoft.CodeAnalysis;
using Microsoft.CodeAnalysis.CSharp;
using Microsoft.CodeAnalysis.CSharp.Syntax;

var options = new JsonSerializerOptions(JsonSerializerDefaults.Web);
var runtime = Path.GetDirectoryName(typeof(object).Assembly.Location);
var references = ((string)AppContext.GetData("TRUSTED_PLATFORM_ASSEMBLIES")!)
    .Split(Path.PathSeparator)
    .Where(path => Path.GetDirectoryName(path) == runtime)
    .Select(path => MetadataReference.CreateFromFile(path))
    .ToArray();

while (Console.ReadLine() is { } line)
{
    try
    {
        var request = JsonSerializer.Deserialize<Request>(line, options)!;
        Console.WriteLine(JsonSerializer.Serialize(Resolve(request), options));
    }
    catch (Exception error) when (error is ArgumentException or JsonException or InvalidOperationException)
    {
        Console.WriteLine(JsonSerializer.Serialize(new Result([], "analyzer_input"), options));
    }
}

Result Resolve(Request request)
{
    var trees = request.Sources.ToDictionary(pair => pair.Key,
        pair => CSharpSyntaxTree.ParseText(pair.Value, path: pair.Key));
    var tests = request.TestFiles.Select(path => trees[path].GetRoot()).ToArray();
    var declarations = tests.SelectMany(root => root.DescendantNodes().OfType<MethodDeclarationSyntax>())
        .ToLookup(method => FullName(method, method.Identifier.ValueText), StringComparer.Ordinal);
    var frames = request.Frames.ToLookup(frame => frame.Name, StringComparer.Ordinal);
    var disabled = tests.SelectMany(root => root.DescendantTrivia())
        .Where(trivia => trivia.IsKind(SyntaxKind.DisabledTextTrivia))
        .SelectMany(trivia => Regex.Matches(trivia.ToString(), @"\b\w+\b").Select(match => match.Value))
        .ToHashSet(StringComparer.Ordinal);
    var selected = new HashSet<MethodDeclarationSyntax>();
    foreach (var name in request.Names)
    {
        // A bare display name cannot identify a class, and custom naming can shadow a real method.
        if (!name.Contains('.') || disabled.Contains(name.Split('.')[^1]))
            continue;
        var matches = declarations[name].ToArray();
        if (matches.Length != 1)
            continue;
        var definition = matches[0];
        if (!definition.ContainsDiagnostics && !definition.ContainsDirectives
            && (IsTest(definition) || frames[name].Any(frame => InDefinition(frame, definition))))
            selected.Add(definition);
    }
    if (selected.Count == 0)
        return new([], "no_unique_test_definition");
    if (request.Before.Count == 0)
        return new([], "no_resolved_changed_reference");

    var baseline = request.Before.Where(pair => pair.Value is not null)
        .ToDictionary(pair => pair.Key, pair => CSharpSyntaxTree.ParseText(pair.Value!).GetRoot()
            .DescendantNodes().Where(IsSymbolDeclaration).ToLookup(DeclarationKey, StringComparer.Ordinal));
    var compilation = CSharpCompilation.Create("Opportunity", trees.Values, references,
        new CSharpCompilationOptions(OutputKind.DynamicallyLinkedLibrary));
    var witnesses = new HashSet<Witness>();
    foreach (var test in selected)
    {
        var model = compilation.GetSemanticModel(test.SyntaxTree);
        SyntaxNode? body = test.Body ?? (SyntaxNode?)test.ExpressionBody;
        if (body is null)
            continue;
        foreach (var expression in body.DescendantNodesAndSelf().OfType<ExpressionSyntax>())
        {
            if (expression is not (SimpleNameSyntax or ObjectCreationExpressionSyntax or ImplicitObjectCreationExpressionSyntax
                or MemberAccessExpressionSyntax or InvocationExpressionSyntax))
                continue;
            var symbol = model.GetSymbolInfo(expression).Symbol;
            if (symbol is IMethodSymbol { ReducedFrom: not null } reduced)
                symbol = reduced.ReducedFrom;
            if (symbol is null || !symbol.OriginalDefinition.DeclaringSyntaxReferences.Any(reference =>
                    IsChanged(reference.GetSyntax())))
                continue;
            var span = (expression switch
            {
                MemberAccessExpressionSyntax access => access.Name,
                InvocationExpressionSyntax { Expression: MemberAccessExpressionSyntax access } => access.Name,
                InvocationExpressionSyntax invocation => invocation.Expression,
                _ => expression,
            }).GetLocation().GetLineSpan();
            witnesses.Add(new(span.Path, span.StartLinePosition.Line + 1));
        }
    }
    return new(witnesses.OrderBy(w => w.Path).ThenBy(w => w.Line).ToArray(), "no_resolved_changed_reference");

    bool IsChanged(SyntaxNode current)
    {
        string path = current.SyntaxTree.FilePath;
        if (!request.Before.ContainsKey(path) || !IsSymbolDeclaration(current)
            || current.ContainsDiagnostics || current.ContainsDirectives)
            return false;
        if (!baseline.TryGetValue(path, out var prior))
            return true;
        var candidates = prior[DeclarationKey(current)].ToArray();
        return candidates.Length == 0 || (candidates.Length == 1 && !candidates[0].ContainsDiagnostics
            && !candidates[0].ContainsDirectives && !Shape(candidates[0]).IsEquivalentTo(Shape(current)));
    }
}

static bool IsTest(MethodDeclarationSyntax method) => method.AttributeLists
    .SelectMany(list => list.Attributes).Any(attribute =>
    {
        string name = attribute.Name.ToString().Split('.')[^1];
        bool customName = attribute.ArgumentList?.Arguments.Any(argument =>
            argument.NameEquals?.Name.Identifier.ValueText is "DisplayName" or "TestName") == true;
        return !customName && name is ("Fact" or "FactAttribute" or "Theory" or "TheoryAttribute"
            or "Test" or "TestAttribute" or "TestMethod" or "TestMethodAttribute"
            or "DataTestMethod" or "DataTestMethodAttribute" or "TestCase" or "TestCaseAttribute");
    });

static bool InDefinition(Frame frame, MethodDeclarationSyntax definition)
{
    var location = definition.GetLocation().GetLineSpan();
    return frame.Path == location.Path && frame.Line > location.StartLinePosition.Line
        && frame.Line <= location.EndLinePosition.Line + 1;
}

static string FullName(SyntaxNode node, string name)
{
    var containers = node.Ancestors().Reverse().Select(parent => parent switch
    {
        BaseNamespaceDeclarationSyntax space => space.Name.ToString(),
        TypeDeclarationSyntax type => type.Identifier.ValueText,
        _ => null,
    });
    return string.Join(".", containers.OfType<string>().Append(name));
}

static bool IsSymbolDeclaration(SyntaxNode node) => node is BaseMethodDeclarationSyntax or PropertyDeclarationSyntax
    or EventDeclarationSyntax or TypeDeclarationSyntax or EnumDeclarationSyntax or EnumMemberDeclarationSyntax
    || node is VariableDeclaratorSyntax { Parent.Parent: BaseFieldDeclarationSyntax };

static SyntaxNode Shape(SyntaxNode node) => node switch
{
    TypeDeclarationSyntax type => type.WithMembers(default),
    _ => node,
};

static string DeclarationKey(SyntaxNode node)
{
    var identity = node switch
    {
        MethodDeclarationSyntax method => method.Identifier.ValueText
            + "`" + (method.TypeParameterList?.Parameters.Count ?? 0) + Parameters(method.ParameterList),
        ConstructorDeclarationSyntax ctor => ctor.Identifier.ValueText + Parameters(ctor.ParameterList),
        OperatorDeclarationSyntax op => op.OperatorToken.ValueText + Parameters(op.ParameterList),
        ConversionOperatorDeclarationSyntax conversion => conversion.Type + Parameters(conversion.ParameterList),
        PropertyDeclarationSyntax property => property.Identifier.ValueText,
        EventDeclarationSyntax ev => ev.Identifier.ValueText,
        BaseTypeDeclarationSyntax type => type.Identifier.ValueText,
        EnumMemberDeclarationSyntax member => member.Identifier.ValueText,
        VariableDeclaratorSyntax variable => variable.Identifier.ValueText,
        _ => "",
    };
    return node.Kind() + ":" + FullName(node, identity);
}

static string Parameters(BaseParameterListSyntax parameters) => "("
    + string.Join(",", parameters.Parameters.Select(p => p.Modifiers.ToString() + " " + p.Type)) + ")";

record Request(Dictionary<string, string> Sources, string[] TestFiles, Dictionary<string, string?> Before,
    string[] Names, Frame[] Frames);
record Frame(string Name, string Path, int Line);
record Witness(string Path, int Line);
record Result(Witness[] Witnesses, string Reason);
